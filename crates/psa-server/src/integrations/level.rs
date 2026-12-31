//! Level.io (#24) on the server: the REST client (cursor paging), the check the server's schedule
//! runs every few minutes (groups, devices into assets, active alerts into tickets, resolved
//! alerts), and the commands behind Settings > Level. The API key never leaves the server: the
//! screens learn only whether one is kept. Rules: `psa_core::level`; storage: `psa_store::level`.

use super::*;
use psa_store::LevelGroupRow;
use std::collections::{BTreeMap, BTreeSet};

/// An HTTP call to an outside service that did not work: the status when it answered.
#[derive(Debug, Clone)]
pub(crate) struct ApiError {
    pub status: Option<u16>,
    pub sentence: String,
}

/// What a ureq call gives back.
pub(crate) type HttpResult = Result<ureq::http::Response<ureq::Body>, ureq::Error>;

/// The client for outside services. No proxy from the environment, no redirects followed (a key
/// must not travel to another address), and an error status is read like any answer, for its body.
pub(crate) fn http_agent() -> ureq::Agent {
    let tls = ureq::tls::TlsConfig::builder().unversioned_rustls_crypto_provider(crate::net::provider()).build();
    ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(10)))
        .timeout_global(Some(Duration::from_secs(30)))
        .max_redirects(0)
        .http_status_as_error(false)
        .proxy(None)
        .tls_config(tls)
        .build()
        .new_agent()
}

/// The answer's body as JSON, however big it is.
pub(crate) fn read_json(mut resp: ureq::http::Response<ureq::Body>) -> Result<Value, String> {
    serde_json::from_reader(resp.body_mut().as_reader()).map_err(|e| format!("Failed to read JSON: {e}"))
}

/// Turns a ureq answer into JSON or a sentence naming the service.
pub(crate) fn json_answer(service: &str, url: &str, r: HttpResult) -> Result<Value, ApiError> {
    match r {
        Ok(mut resp) if resp.status().as_u16() >= 400 => {
            let code = resp.status().as_u16();
            // At most 10 MB of an error body.
            let body = resp.body_mut().read_to_string().unwrap_or_default();
            let v: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
            let detail = v["error"]
                .as_str()
                .or(v["errors"][0].as_str())
                .or(v["error_description"].as_str())
                .or(v["message"].as_str())
                .map(str::to_string)
                .unwrap_or_else(|| body.chars().take(120).collect());
            Err(ApiError { status: Some(code), sentence: api_failure_sentence(service, Some(code), &detail, url) })
        }
        Ok(resp) => read_json(resp).map_err(|e| ApiError { status: None, sentence: format!("{service} answered something the PSA could not read ({e}).") }),
        Err(t) => Err(ApiError { status: None, sentence: api_failure_sentence(service, None, &t.to_string(), url) }),
    }
}

pub(crate) struct LevelApi {
    base: String,
    key: String,
    agent: ureq::Agent,
}

impl LevelApi {
    pub(crate) fn new(base: &str, key: &str) -> LevelApi {
        LevelApi { base: base.trim_end_matches('/').to_string(), key: key.to_string(), agent: http_agent() }
    }

    fn get(&self, path: &str, query: &[(&str, String)]) -> Result<Value, ApiError> {
        let url = format!("{}{path}", self.base);
        let mut rq = self.agent.get(&url).header("Authorization", &self.key).header("Accept", "application/json");
        for (k, v) in query {
            rq = rq.query(k, v);
        }
        json_answer("Level", &self.base, rq.call())
    }

    /// Every item of a list, page by page (100 at a time, `starting_after` the last id).
    fn list(&self, path: &str, extra: &[(&str, String)]) -> Result<Vec<Value>, ApiError> {
        let mut out = vec![];
        let mut after: Option<String> = None;
        for _ in 0..500 {
            let mut q = extra.to_vec();
            q.push(("limit", "100".into()));
            if let Some(a) = &after {
                q.push(("starting_after", a.clone()));
            }
            let v = self.get(path, &q)?;
            let data = v["data"].as_array().cloned().ok_or(ApiError { status: None, sentence: "Level's answer had no list of data in it.".into() })?;
            let more = v["has_more"].as_bool().unwrap_or(false);
            after = data.last().and_then(|x| x["id"].as_str()).map(str::to_string);
            out.extend(data);
            if !more || after.is_none() {
                return Ok(out);
            }
        }
        Err(ApiError { status: None, sentence: "Level kept saying there was more after 50,000 items, so the PSA stopped reading.".into() })
    }
}

fn text(v: &Value, k: &str) -> String {
    v[k].as_str().unwrap_or("").to_string()
}

pub(crate) fn alert_of(v: &Value) -> LevelAlert {
    LevelAlert {
        id: text(v, "id"),
        device_id: text(v, "device_id"),
        device_hostname: text(v, "device_hostname"),
        name: text(v, "name"),
        description: text(v, "description"),
        payload: text(v, "payload"),
        severity: text(v, "severity"),
        is_resolved: v["is_resolved"].as_bool().unwrap_or(false),
    }
}

fn device_of(v: &Value) -> LevelDevice {
    LevelDevice { id: text(v, "id"), hostname: text(v, "hostname"), nickname: text(v, "nickname"), role: text(v, "role"), group_id: v["group_id"].as_str().map(str::to_string), serial_number: text(v, "serial_number"), platform: text(v, "platform"), last_seen_at: text(v, "last_seen_at") }
}

fn group_of(v: &Value) -> LevelGroup {
    LevelGroup { id: text(v, "id"), name: text(v, "name"), parent_id: v["parent_id"].as_str().map(str::to_string) }
}

fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

impl Server {
    /// The API client from the settings, or a sentence saying Level is not set up.
    fn level_api(&self) -> R<(LevelApi, LevelSettings)> {
        let d = lk(&self.desk);
        let (settings, _, _, _) = d.level_settings()?;
        let (key, _) = d.level_secrets()?;
        if key.is_empty() {
            return Err("Level is not set up: paste an API key in Settings > Level.".into());
        }
        Ok((LevelApi::new(&settings.base_url, &key), settings))
    }


    /// One check of Level, recorded with its time and outcome. Never two at once.
    pub fn level_poll(&self, now: Ts) -> R<String> {
        if self.level_busy.swap(true, Ordering::SeqCst) {
            return Err("Level is being checked right now; look again in a moment.".into());
        }
        self.level_soon.store(false, Ordering::Relaxed);
        let before = self.changes();
        let r = self.level_poll_inner(now);
        let _ = lk(&self.desk).level_record_try(&r, now);
        self.level_busy.store(false, Ordering::SeqCst);
        if self.changes() != before {
            self.publish("level");
        }
        r
    }

    fn level_poll_inner(&self, now: Ts) -> R<String> {
        let (api, settings) = self.level_api()?;
        let e = |x: ApiError| x.sentence;
        let groups: Vec<LevelGroup> = api.list("/groups", &[]).map_err(e)?.iter().map(group_of).collect();
        let devices: Vec<LevelDevice> = api.list("/devices", &[]).map_err(e)?.iter().map(device_of).collect();
        let mut per_group: BTreeMap<String, i64> = BTreeMap::new();
        for dv in &devices {
            if let Some(g) = &dv.group_id {
                *per_group.entry(g.clone()).or_default() += 1;
            }
        }
        // Groups and devices: the desk is held only for the writing, never during a request.
        let mut device_client: BTreeMap<String, Id> = BTreeMap::new();
        let (mut added, mut waiting_devices) = (0, 0);
        {
            let mut d = lk(&self.desk);
            d.level_groups_seen(&groups, &per_group, now)?;
            let (parents, clients) = d.level_group_tree()?;
            for dv in &devices {
                match level_group_client(dv.group_id.as_deref(), &parents, &clients) {
                    Some(c) => {
                        let (_, new) = d.import_asset_host(LEVEL_SOURCE, &dv.id, c, &dv.device_kind(), &dv.asset_name(), &dv.hostname, &dv.serial_number, parse_seen(&dv.last_seen_at), now)?;
                        added += new as usize;
                        device_client.insert(dv.id.clone(), c);
                    }
                    None => waiting_devices += 1,
                }
            }
        }
        // Active alerts: one ticket each, once.
        let active: Vec<LevelAlert> = api.list("/alerts", &[("status", "active".into())]).map_err(e)?.iter().map(alert_of).collect();
        let (mut opened, mut below, mut waiting_alerts) = (0, 0, 0);
        {
            let mut d = lk(&self.desk);
            for a in &active {
                if d.level_alert(&a.id)?.is_some() {
                    continue;
                }
                let client = match device_client.get(&a.device_id) {
                    Some(c) => Some(*c),
                    None => d.asset_by_external(LEVEL_SOURCE, &a.device_id)?.map(|x| x.1),
                };
                match client {
                    Some(c) => {
                        if d.level_open_alert(a, c, false, now)?.1 {
                            opened += 1;
                        } else {
                            below += 1;
                        }
                    }
                    None => waiting_alerts += 1,
                }
            }
        }
        {
            let ids: Vec<String> = active.iter().map(|a| a.id.clone()).collect();
            lk(&self.desk).level_close_recorded_except(&ids, now)?;
        }
        // Alerts with a ticket that are no longer active: ask Level about each.
        let active_ids: BTreeSet<&str> = active.iter().map(|a| a.id.as_str()).collect();
        let open = lk(&self.desk).level_open_alerts()?;
        let mut gone = vec![];
        for id in open.iter().filter(|id| !active_ids.contains(id.as_str())) {
            match api.get(&format!("/alerts/{id}"), &[]) {
                Ok(v) if v["is_resolved"].as_bool() == Some(true) => gone.push(alert_of(&v)),
                Ok(_) => {}
                // Deleted in Level: as good as resolved.
                Err(ApiError { status: Some(404), .. }) => gone.push(LevelAlert { id: id.clone(), name: "the alert".into(), ..Default::default() }),
                Err(x) => return Err(x.sentence),
            }
        }
        let mut resolved = 0;
        {
            let mut d = lk(&self.desk);
            for a in &gone {
                let mut a = a.clone();
                if a.name.is_empty() {
                    a.name = "the alert".into();
                }
                resolved += d.level_resolve_alert(&a, settings.resolve_tickets, now)? as usize;
            }
        }
        let mut s = format!("{} ({} new)", plural(devices.len(), "device", "devices"), added);
        if waiting_devices > 0 {
            s.push_str(&format!(", {waiting_devices} in groups not given to a client yet"));
        }
        s.push_str(&format!("; {}, {} opened", plural(active.len(), "active alert", "active alerts"), plural(opened, "ticket", "tickets")));
        if below > 0 {
            s.push_str(&format!(", {below} below the minimum severity recorded without a ticket"));
        }
        if waiting_alerts > 0 {
            s.push_str(&format!(", {waiting_alerts} waiting for their group to be given a client"));
        }
        s.push_str(&format!("; {} resolved.", plural(resolved, "alert", "alerts")));
        Ok(s)
    }
}

// ------------------------------------------------------------ commands

#[derive(Serialize)]
pub(crate) struct LevelGroupView {
    id: String,
    name: String,
    path: String,
    client_id: Option<Id>,
    /// "Acme (from Acme)" when the client comes from a group above.
    effective_client: Option<String>,
    devices: i64,
}

#[derive(Serialize)]
pub(crate) struct ClientPick {
    pub(crate) id: Id,
    pub(crate) name: String,
}

#[derive(Serialize)]
pub(crate) struct LevelView {
    settings: LevelSettings,
    key_set: bool,
    secret_set: bool,
    /// What the last check did and when it last worked, in a sentence.
    status: String,
    /// The last check failed.
    failing: bool,
    groups: Vec<LevelGroupView>,
    clients: Vec<ClientPick>,
    /// This PSA serves a team (webhooks are possible only then).
    team: bool,
    /// Whether the webhook receiver listens, in a sentence ("" when webhooks are off).
    webhook: String,
}

pub(crate) fn level_settings(s: &Ctx) -> R<LevelView> {
    let t = now();
    let d = s.desk()?;
    let (settings, key_set, secret_set, st) = d.level_settings()?;
    let groups = d
        .level_groups()?
        .into_iter()
        .map(|g: LevelGroupRow| LevelGroupView { id: g.id, name: g.name, path: g.path, client_id: g.client_id, effective_client: g.effective_client, devices: g.devices })
        .collect();
    let clients = d.list_clients("")?.into_iter().map(|c| ClientPick { id: c.id, name: c.name }).collect();
    drop(d);
    let webhook = s.srv.level_hook_text(&settings);
    Ok(LevelView { status: st.sentence(&|x| short_local(x, t)), failing: !st.last_error.is_empty(), settings, key_set, secret_set, groups, clients, team: s.srv.serving.load(Ordering::Relaxed), webhook })
}

/// `api_key`, `webhook_secret`: None keeps the one kept, "" clears it.
pub(crate) fn save_level_settings(s: &Ctx, settings: LevelSettings, api_key: Option<String>, webhook_secret: Option<String>) -> R<()> {
    s.srv.level_save(&settings, api_key.as_deref(), webhook_secret.as_deref())
}

impl Server {
    pub(crate) fn level_save(&self, settings: &LevelSettings, api_key: Option<&str>, webhook_secret: Option<&str>) -> R<()> {
        if settings.webhook_enabled && !self.serving.load(Ordering::Relaxed) {
            let was_on = lk(&self.desk).level_settings()?.0.webhook_enabled;
            if !was_on {
                return Err("Webhooks need a team server that Level can reach. This PSA works alone, so it checks Level on its schedule instead; leave webhooks off.".into());
            }
        }
        lk(&self.desk).set_level_settings(settings, api_key, webhook_secret)
    }

    /// Tries the key against Level without changing anything here.
    pub(crate) fn level_test_run(&self) -> R<String> {
        let (api, _) = self.level_api()?;
        let v = api.get("/groups", &[("limit", "100".into())]).map_err(|x| x.sentence)?;
        let n = v["data"].as_array().map(|a| a.len()).unwrap_or(0);
        let more = v["has_more"].as_bool().unwrap_or(false);
        Ok(format!("Connected to Level: the key works and Level has {}{}.", if more { "more than " } else { "" }, plural(n, "group", "groups")))
    }

    /// What a check would find (#70), reading Level and changing nothing here.
    pub(crate) fn level_dry_run(&self) -> R<String> {
        let (api, _) = self.level_api()?;
        let e = |x: ApiError| x.sentence;
        let groups: Vec<LevelGroup> = api.list("/groups", &[]).map_err(e)?.iter().map(group_of).collect();
        let devices: Vec<LevelDevice> = api.list("/devices", &[]).map_err(e)?.iter().map(device_of).collect();
        let alerts = api.list("/alerts", &[]).map_err(e)?.len();
        let known: BTreeSet<String> = lk(&self.desk).level_groups()?.into_iter().map(|g| g.id).collect();
        let new_groups = groups.iter().filter(|g| !known.contains(&g.id)).count();
        Ok(format!(
            "Dry run, nothing changed: Level has {} ({} new here), {} and {} active.",
            plural(groups.len(), "group", "groups"),
            new_groups,
            plural(devices.len(), "device", "devices"),
            plural(alerts, "alert", "alerts")
        ))
    }
}

/// Tries the key against Level without changing anything here (logged as a Test run, #70).
pub(crate) fn level_test(s: &Ctx) -> R<String> {
    s.srv.integration_run(&super::adapters::Level, RunKind::Test, now(), s.me()?)
}

pub(crate) fn set_level_group_client(s: &Ctx, group_id: String, client_id: Option<Id>) -> R<()> {
    s.desk()?.set_level_group_client(&group_id, client_id)
}

/// Checks Level now (the schedule does the same every few minutes; logged as Check now, #70).
pub(crate) fn level_check_now(s: &Ctx) -> R<String> {
    s.srv.integration_run(&super::adapters::Level, RunKind::Check, now(), s.me()?)
}
