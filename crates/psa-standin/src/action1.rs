//! A fake Action1 REST API (3.0), shaped like Action1's API documentation: a token from
//! `POST /api/3.0/oauth2/token` (client id and secret, form-encoded or JSON; a wrong pair is
//! 400 as Action1 answers), `Authorization: Bearer <token>` on every other call (401 when missing
//! or run out), list answers as a `ResultPage` (`items`, `total_items`, `limit`, `from`,
//! `next_page` a full address or ""), `GET /organizations`, `/endpoints/managed/{org}`
//! (`fields=*` adds the missing-update counts), `/endpoints/managed/{org}/{id}/missing-updates`
//! and `/vulnerabilities/{org}`. Tokens can be made to run out quickly to test renewal.

use crate::{lk, HttpServer, Request, Response};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const PREFIX: &str = "/api/3.0";

#[derive(Default)]
pub struct Action1State {
    pub client_id: String,
    pub client_secret: String,
    pub base: String,
    /// Seconds a token lasts (Action1: 3600).
    pub token_life: u64,
    tokens: Vec<(String, Instant)>,
    pub tokens_issued: usize,
    pub orgs: Vec<Value>,
    pub endpoints: BTreeMap<String, Vec<Value>>,
    pub missing: BTreeMap<String, Vec<Value>>,
    pub vulns: BTreeMap<String, Vec<Value>>,
    pub requests: Vec<String>,
    pub fail: Option<u16>,
}

pub struct FakeAction1 {
    pub http: HttpServer,
    pub state: Arc<Mutex<Action1State>>,
}

fn page(base: &str, path: &str, fields: Option<&str>, items: Vec<Value>, r: &Request) -> Response {
    let from: usize = r.q("from").and_then(|f| f.parse().ok()).unwrap_or(0);
    let limit: usize = r.q("limit").and_then(|l| l.parse().ok()).filter(|l| (1..=100).contains(l)).unwrap_or(50);
    let total = items.len();
    let next = if from + limit < total {
        let f = fields.map(|f| format!("fields={}&", f.replace('*', "%2A"))).unwrap_or_default();
        format!("{base}{path}?{f}from={}&limit={limit}", from + limit)
    } else {
        String::new()
    };
    Response::json(
        200,
        &json!({ "id": "1", "type": "ResultPage", "name": "", "self": format!("{base}{path}?from={from}&limit={limit}"),
            "items": items.into_iter().skip(from).take(limit).collect::<Vec<_>>(), "total_items": total.to_string(), "limit": limit.to_string(),
            "from": from.to_string(), "next_page": next, "prev_page": "" }),
    )
}

impl Action1State {
    fn answer(&mut self, r: &Request) -> Response {
        if let Some(c) = r.path.strip_prefix("/_control/") {
            return self.control(c, r);
        }
        self.requests.push(r.line());
        let Some(path) = r.path.strip_prefix(PREFIX) else { return Response::json(404, &json!({ "message": "Not found" })) };
        if let Some(code) = self.fail {
            return Response::json(code, &json!({ "message": "Service unavailable" }));
        }
        if path == "/oauth2/token" && r.method == "POST" {
            let mut pairs: BTreeMap<String, String> = r.form().into_iter().collect();
            if let Some(j) = r.json() {
                for k in ["client_id", "client_secret"] {
                    if let Some(v) = j[k].as_str() {
                        pairs.insert(k.into(), v.into());
                    }
                }
            }
            if pairs.get("client_id") != Some(&self.client_id) || pairs.get("client_secret") != Some(&self.client_secret) {
                return Response::json(400, &json!({ "error": "invalid_client", "error_description": "Client authentication failed" }));
            }
            self.tokens_issued += 1;
            let tok = format!("standin-token-{}", self.tokens_issued);
            self.tokens.push((tok.clone(), Instant::now() + Duration::from_secs(self.token_life)));
            return Response::json(200, &json!({ "access_token": tok, "token_type": "Bearer", "expires_in": self.token_life }));
        }
        let bearer = r.header("authorization").and_then(|h| h.strip_prefix("Bearer ")).unwrap_or("");
        if !self.tokens.iter().any(|(t, until)| t == bearer && Instant::now() < *until) {
            return Response::json(401, &json!({ "message": "Invalid or expired token" }));
        }
        if r.method != "GET" {
            return Response::json(405, &json!({ "message": "Read-only stand-in" }));
        }
        let seg: Vec<&str> = path.trim_matches('/').split('/').collect();
        let base = self.base.clone();
        let fields = r.q("fields");
        match seg.as_slice() {
            ["organizations"] => page(&base, path, fields, self.orgs.clone(), r),
            ["endpoints", "managed", org] => {
                let mut items = self.endpoints.get(*org).cloned().unwrap_or_default();
                if fields != Some("*") {
                    for e in items.iter_mut() {
                        if let Some(o) = e.as_object_mut() {
                            o.remove("missing_critical_updates");
                            o.remove("missing_other_updates");
                        }
                    }
                }
                page(&base, path, fields, items, r)
            }
            ["endpoints", "managed", _org, id, "missing-updates"] => page(&base, path, fields, self.missing.get(*id).cloned().unwrap_or_default(), r),
            ["vulnerabilities", org] => page(&base, path, fields, self.vulns.get(*org).cloned().unwrap_or_default(), r),
            _ => Response::json(404, &json!({ "message": "Not found" })),
        }
    }

    fn control(&mut self, what: &str, r: &Request) -> Response {
        let b = r.json().unwrap_or(Value::Null);
        let s = |k: &str| b[k].as_str().unwrap_or("").to_string();
        let n = |k: &str| b[k].as_i64().unwrap_or(0);
        match (r.method.as_str(), what) {
            ("POST", "orgs") => self.add_org(&s("id"), &s("name")),
            ("POST", "endpoints") => self.add_endpoint(&s("org_id"), &s("id"), &s("name"), &s("serial"), n("missing_critical"), n("missing_other")),
            ("POST", "missing") => self.add_missing(&s("endpoint_id"), &s("name"), &s("version"), &s("severity")),
            ("POST", "vulns") => self.add_vuln(&s("org_id"), &s("cve_id"), &s("score"), &s("software"), n("endpoints"), &s("status")),
            ("POST", "token_life") => self.token_life = b["secs"].as_u64().unwrap_or(3600),
            ("POST", "fail") => self.fail = b["status"].as_u64().map(|c| c as u16),
            ("POST", "clear_updates") => {
                self.missing.clear();
                for list in self.endpoints.values_mut() {
                    for e in list.iter_mut() {
                        e["missing_critical_updates"] = json!(0);
                        e["missing_other_updates"] = json!(0);
                    }
                }
            }
            ("GET", "requests") => return Response::json(200, &json!(self.requests)),
            _ => return Response::json(404, &json!({ "message": "Not found" })),
        }
        Response::json(200, &json!({ "ok": true }))
    }

    pub fn add_org(&mut self, id: &str, name: &str) {
        self.orgs.push(json!({ "id": id, "type": "Organization", "name": name, "self": format!("{}/organizations/{id}", self.base) }));
    }

    pub fn add_endpoint(&mut self, org: &str, id: &str, name: &str, serial: &str, critical: i64, other: i64) {
        self.endpoints.entry(org.into()).or_default().push(json!({
            "id": id, "type": "Endpoint", "name": name, "device_name": name, "serial": serial, "OS": "Windows 11 Pro", "platform": "Windows_64",
            "status": "Connected", "online_status": "ONLINE", "last_seen": "2026-12-14_12-00-00", "user": "ACME\\front",
            "missing_critical_updates": critical, "missing_other_updates": other,
        }));
    }

    pub fn add_missing(&mut self, endpoint: &str, name: &str, version: &str, severity: &str) {
        let n = self.missing.get(endpoint).map(|v| v.len()).unwrap_or(0);
        self.missing.entry(endpoint.into()).or_default().push(json!({
            "id": format!("{endpoint}-upd-{n}"), "type": "MissingUpdate", "name": name, "version": version,
            "security_severity": severity, "release_date": "2026-12-09", "update_type": "Windows", "approval_status": "New",
        }));
    }

    pub fn add_vuln(&mut self, org: &str, cve: &str, score: &str, software: &str, endpoints: i64, status: &str) {
        self.vulns.entry(org.into()).or_default().push(json!({
            "cve_id": cve, "type": "Vulnerability", "cvss_score": score, "software": [{ "name": software, "version": "1.0" }],
            "endpoints_count": endpoints, "remediation_status": if status.is_empty() { "New" } else { status },
        }));
    }
}

impl FakeAction1 {
    pub fn start(client_id: &str, client_secret: &str) -> FakeAction1 {
        let state = Arc::new(Mutex::new(Action1State { client_id: client_id.into(), client_secret: client_secret.into(), token_life: 3600, ..Default::default() }));
        let st = state.clone();
        let http = HttpServer::start(Arc::new(move |r: &Request| lk(&st).answer(r)));
        lk(&state).base = format!("{}{PREFIX}", http.url());
        FakeAction1 { http, state }
    }

    /// What the PSA's custom address points at instead of https://app.action1.com/api/3.0.
    pub fn base_url(&self) -> String {
        format!("{}{PREFIX}", self.http.url())
    }

    pub fn with<T>(&self, f: impl FnOnce(&mut Action1State) -> T) -> T {
        f(&mut lk(&self.state))
    }

    pub fn requests(&self) -> Vec<String> {
        lk(&self.state).requests.clone()
    }
}
