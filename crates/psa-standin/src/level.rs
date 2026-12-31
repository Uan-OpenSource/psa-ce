//! A fake Level REST API (v2), shaped like Level's published OpenAPI file: the API key in the
//! `Authorization` header (401 `{"error":"Access denied"}` otherwise), list answers
//! `{"data": [...], "has_more": bool}` with cursor paging (`limit` 1 to 100, default 20;
//! `starting_after` an id), `GET /v2/groups`, `/v2/devices` (filter `group_id`),
//! `/v2/devices/{id}`, `/v2/alerts` (filters `status=active|resolved`, `device_id`) and
//! `/v2/alerts/{id}`. Tests change it through the methods here, `check.py` through
//! `/_control/...` (no key needed: not part of Level).

use crate::{lk, HttpServer, Request, Response};
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};

#[derive(Default)]
pub struct LevelState {
    pub api_key: String,
    pub groups: Vec<Value>,
    pub devices: Vec<Value>,
    pub alerts: Vec<Value>,
    /// Every API request, as "GET /v2/alerts?status=active&limit=100".
    pub requests: Vec<String>,
    /// Answer every API request with this status (a Level outage), until cleared.
    pub fail: Option<u16>,
}

pub struct FakeLevel {
    pub http: HttpServer,
    pub state: Arc<Mutex<LevelState>>,
}

/// The current time as Level writes it ("2026-12-14T12:00:00.000Z"), without a date crate.
fn now_iso() -> String {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
    let (days, rem) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.000Z", rem / 3600, rem % 3600 / 60, rem % 60)
}

/// A device as the real API returns it: `last_seen_at` is "the current time if the device is
/// online" (the published description), the stored time only when it is offline.
fn as_listed(d: &Value) -> Value {
    let mut d = d.clone();
    if d["online"] == true {
        d["last_seen_at"] = json!(now_iso());
    }
    d
}

fn page(items: Vec<Value>, r: &Request) -> Response {
    let limit = match r.q("limit") {
        None => 20,
        Some(l) => match l.parse::<usize>() {
            Ok(n) if (1..=100).contains(&n) => n,
            _ => return Response::json(422, &json!({ "errors": ["limit must be between 1 and 100"] })),
        },
    };
    let start = match r.q("starting_after") {
        Some(after) => match items.iter().position(|x| x["id"] == after) {
            Some(i) => i + 1,
            None => return Response::json(422, &json!({ "errors": ["starting_after is not a valid id"] })),
        },
        None => 0,
    };
    let rest: Vec<Value> = items.into_iter().skip(start).collect();
    let has_more = rest.len() > limit;
    Response::json(200, &json!({ "data": rest.into_iter().take(limit).collect::<Vec<_>>(), "has_more": has_more }))
}

fn not_found() -> Response {
    Response::json(404, &json!({ "error": "Record not found" }))
}

impl LevelState {
    fn answer(&mut self, r: &Request) -> Response {
        if let Some(c) = r.path.strip_prefix("/_control/") {
            return self.control(c, r);
        }
        self.requests.push(r.line());
        if r.header("authorization") != Some(self.api_key.as_str()) {
            return Response::json(401, &json!({ "error": "Access denied" }));
        }
        if let Some(code) = self.fail {
            return Response::json(code, &json!({ "error": "Service unavailable" }));
        }
        if r.method != "GET" {
            return Response::json(404, &json!({ "error": "Not found" }));
        }
        let seg: Vec<&str> = r.path.trim_matches('/').split('/').collect();
        match seg.as_slice() {
            ["v2", "groups"] => page(self.groups.clone(), r),
            ["v2", "devices"] => {
                let g = r.q("group_id");
                page(self.devices.iter().filter(|d| g.is_none_or(|g| d["group_id"] == g)).map(as_listed).collect(), r)
            }
            ["v2", "devices", id] => self.devices.iter().find(|d| d["id"] == *id).map(|d| Response::json(200, &as_listed(d))).unwrap_or_else(not_found),
            ["v2", "alerts"] => {
                let status = r.q("status");
                if status.is_some_and(|s| s != "active" && s != "resolved") {
                    return Response::json(422, &json!({ "errors": ["status must be active or resolved"] }));
                }
                let dev = r.q("device_id");
                let list = self
                    .alerts
                    .iter()
                    .filter(|a| status.is_none_or(|s| a["is_resolved"].as_bool() == Some(s == "resolved")))
                    .filter(|a| dev.is_none_or(|d| a["device_id"] == d))
                    .cloned()
                    .collect();
                page(list, r)
            }
            ["v2", "alerts", id] => self.alerts.iter().find(|a| a["id"] == *id).map(|a| Response::json(200, a)).unwrap_or_else(not_found),
            _ => not_found(),
        }
    }

    fn control(&mut self, what: &str, r: &Request) -> Response {
        let body = r.json().unwrap_or(Value::Null);
        let s = |k: &str| body[k].as_str().unwrap_or("").to_string();
        let o = |k: &str| body[k].as_str().map(str::to_string);
        match (r.method.as_str(), what) {
            ("POST", "groups") => self.add_group(&s("id"), &s("name"), o("parent_id").as_deref()),
            ("POST", "devices") => self.add_device(&s("id"), &s("hostname"), o("group_id").as_deref(), &s("serial_number"), o("role").as_deref()),
            ("POST", "alerts") => self.add_alert(&s("id"), &s("device_id"), &s("name"), &s("severity")),
            ("POST", "fail") => self.fail = body["status"].as_u64().map(|c| c as u16),
            ("GET", "requests") => return Response::json(200, &json!(self.requests)),
            // check.py raises or lowers an alert's severity: POST alerts/{id}/severity {severity}.
            ("POST", w) if w.starts_with("alerts/") && w.ends_with("/severity") => {
                let id = &w["alerts/".len()..w.len() - "/severity".len()];
                match self.alerts.iter_mut().find(|a| a["id"] == id) {
                    Some(a) => a["severity"] = json!(s("severity")),
                    None => return not_found(),
                }
            }
            ("POST", w) if w.starts_with("alerts/") && w.ends_with("/resolve") => {
                let id = &w["alerts/".len()..w.len() - "/resolve".len()];
                if !self.resolve_alert(id) {
                    return not_found();
                }
            }
            _ => return not_found(),
        }
        Response::json(200, &json!({ "ok": true }))
    }

    pub fn add_group(&mut self, id: &str, name: &str, parent: Option<&str>) {
        self.groups.push(json!({ "id": id, "parent_id": parent, "child_ids": [], "name": name, "device_count": 0, "descendent_device_count": 0 }));
        if let Some(p) = parent {
            if let Some(g) = self.groups.iter_mut().find(|g| g["id"] == p) {
                g["child_ids"].as_array_mut().map(|a| a.push(json!(id)));
            }
        }
    }

    /// Sets a device's online flag and `last_seen_at` as the real API reports them: an online
    /// device reports the time of the request itself (so the stand-in answers with the current
    /// time when listing), an offline one its stored time, which may be null (#89).
    pub fn set_device_seen(&mut self, id: &str, online: bool, last_seen_at: Option<&str>) {
        if let Some(d) = self.devices.iter_mut().find(|d| d["id"] == id) {
            d["online"] = json!(online);
            d["last_seen_at"] = last_seen_at.map_or(Value::Null, |t| json!(t));
        }
    }

    pub fn set_device_platform(&mut self, id: &str, platform: Option<&str>, nickname: Option<&str>) {
        if let Some(d) = self.devices.iter_mut().find(|d| d["id"] == id) {
            d["platform"] = platform.map_or(Value::Null, |t| json!(t));
            d["nickname"] = nickname.map_or(Value::Null, |t| json!(t));
        }
    }

    pub fn add_device(&mut self, id: &str, hostname: &str, group: Option<&str>, serial: &str, role: Option<&str>) {
        self.devices.push(json!({
            "id": id, "hostname": hostname, "nickname": null, "role": role, "group_id": group, "tags": [], "flag": null,
            "maintenance_mode": false, "online": true, "notes": null, "manufacturer": "Dell", "model": "OptiPlex 7090",
            "architecture": "amd64", "serial_number": if serial.is_empty() { Value::Null } else { json!(serial) },
            "platform": "Windows", "last_seen_at": "2026-12-14T12:00:00.000Z",
        }));
        if let Some(g) = group.and_then(|g| self.groups.iter_mut().find(|x| x["id"] == g)) {
            g["device_count"] = json!(g["device_count"].as_i64().unwrap_or(0) + 1);
        }
    }

    pub fn add_alert(&mut self, id: &str, device: &str, name: &str, severity: &str) {
        let host = self.devices.iter().find(|d| d["id"] == device).and_then(|d| d["hostname"].as_str()).unwrap_or("").to_string();
        self.alerts.push(json!({
            "id": id, "device_id": device, "device_hostname": host, "name": name, "description": format!("{name} on {host}"),
            "payload": "4.37% (10.39 GB) remaining", "severity": severity, "is_resolved": false,
            "started_at": "2026-12-14T12:00:00.000Z", "resolved_at": null,
        }));
    }

    pub fn resolve_alert(&mut self, id: &str) -> bool {
        match self.alerts.iter_mut().find(|a| a["id"] == id) {
            Some(a) => {
                a["is_resolved"] = json!(true);
                a["resolved_at"] = json!("2026-12-14T13:00:00.000Z");
                true
            }
            None => false,
        }
    }
}

impl FakeLevel {
    pub fn start(api_key: &str) -> FakeLevel {
        let state = Arc::new(Mutex::new(LevelState { api_key: api_key.into(), ..Default::default() }));
        let st = state.clone();
        let http = HttpServer::start(Arc::new(move |r: &Request| lk(&st).answer(r)));
        FakeLevel { http, state }
    }

    /// What the PSA's "API address" setting points at instead of https://api.level.io/v2.
    pub fn base_url(&self) -> String {
        format!("{}/v2", self.http.url())
    }

    pub fn with<T>(&self, f: impl FnOnce(&mut LevelState) -> T) -> T {
        f(&mut lk(&self.state))
    }

    pub fn requests(&self) -> Vec<String> {
        lk(&self.state).requests.clone()
    }
}
