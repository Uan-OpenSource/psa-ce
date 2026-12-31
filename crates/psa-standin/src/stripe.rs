//! A fake Stripe API (#43), shaped like Stripe's API reference: form-encoded POST bodies with
//! bracketed keys (`line_items[0][price]`), `Authorization: Bearer <secret key>` (401 with an
//! `error` object when wrong), list answers as `{"object": "list", "data": [...], "has_more"}`,
//! and these calls only:
//! - `GET /v1/balance` (Test connection)
//! - `POST /v1/prices` (`unit_amount`, `currency`, `product_data[name]`)
//! - `POST /v1/payment_links` (`line_items[0][price]`, `line_items[0][quantity]`, `metadata[...]`,
//!   `restrictions[completed_sessions][limit]`) and `POST /v1/payment_links/{id}` (`active`)
//! - `GET /v1/checkout/sessions?payment_link=...&status=complete`
//! - `GET /v1/payment_intents/{id}` (`expand[]=latest_charge.balance_transaction` gives the fee)
//! - `GET /v1/refunds?payment_intent=...`
//!
//! Control paths for tests: `POST /_control/stripe/pay {"link": "plink_..", "fee": 123}` (a card
//! payment through the link's page, the fee default 2.9% + 30c), `POST /_control/stripe/refund
//! {"payment_intent": "pi_..", "amount": 500}`, `POST /_control/stripe/fail {"status": 500}`,
//! `GET /_control/stripe/links`. No card data exists anywhere: a "payment" is only a record.

use crate::{lk, HttpServer, Request, Response};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

#[derive(Default)]
pub struct StripeState {
    pub secret: String,
    pub base: String,
    n: u64,
    pub prices: BTreeMap<String, Value>,
    pub links: BTreeMap<String, Value>,
    pub sessions: Vec<Value>,
    pub intents: BTreeMap<String, Value>,
    pub refunds: Vec<Value>,
    pub requests: Vec<String>,
    pub fail: Option<u16>,
}

pub struct FakeStripe {
    pub http: HttpServer,
    pub state: Arc<Mutex<StripeState>>,
}

fn err(status: u16, kind: &str, message: &str) -> Response {
    Response::json(status, &json!({ "error": { "type": kind, "message": message } }))
}

fn list(data: Vec<Value>, url: &str) -> Response {
    Response::json(200, &json!({ "object": "list", "data": data, "has_more": false, "url": url }))
}

impl StripeState {
    fn id(&mut self, prefix: &str) -> String {
        self.n += 1;
        format!("{prefix}_standin{:06}", self.n)
    }

    fn answer(&mut self, r: &Request) -> Response {
        if let Some(c) = r.path.strip_prefix("/_control/stripe/") {
            return self.control(c, r);
        }
        self.requests.push(r.line());
        if let Some(code) = self.fail {
            return err(code, "api_error", "Stripe is having trouble (stand-in).");
        }
        let key = r.header("authorization").and_then(|h| h.strip_prefix("Bearer ")).unwrap_or("");
        if key != self.secret {
            return err(401, "invalid_request_error", "Invalid API Key provided.");
        }
        let form: BTreeMap<String, String> = r.form().into_iter().collect();
        let seg: Vec<&str> = r.path.trim_matches('/').split('/').collect();
        match (r.method.as_str(), seg.as_slice()) {
            ("GET", ["v1", "balance"]) => Response::json(200, &json!({ "object": "balance", "livemode": false, "available": [{ "amount": 0, "currency": "usd" }] })),
            ("POST", ["v1", "prices"]) => {
                let amount: i64 = form.get("unit_amount").and_then(|v| v.parse().ok()).unwrap_or(0);
                if amount <= 0 || form.get("currency").map(String::as_str) != Some("usd") {
                    return err(400, "invalid_request_error", "unit_amount and currency=usd are required.");
                }
                let id = self.id("price");
                let prod = self.id("prod");
                let p = json!({ "id": id, "object": "price", "unit_amount": amount, "currency": "usd", "product": prod, "nickname": form.get("product_data[name]") });
                self.prices.insert(id, p.clone());
                Response::json(200, &p)
            }
            ("POST", ["v1", "payment_links"]) => {
                let Some(price) = form.get("line_items[0][price]").and_then(|p| self.prices.get(p)).cloned() else {
                    return err(400, "invalid_request_error", "No such price.");
                };
                let id = self.id("plink");
                let metadata: BTreeMap<String, String> = form.iter().filter_map(|(k, v)| k.strip_prefix("metadata[").and_then(|k| k.strip_suffix(']')).map(|k| (k.to_string(), v.clone()))).collect();
                let l = json!({
                    "id": id, "object": "payment_link", "active": true, "url": format!("{}/pay/{id}", self.base),
                    "metadata": metadata, "amount": price["unit_amount"], "currency": "usd",
                    "limit": form.get("restrictions[completed_sessions][limit]").and_then(|v| v.parse::<i64>().ok()),
                });
                self.links.insert(id, l.clone());
                Response::json(200, &l)
            }
            ("POST", ["v1", "payment_links", id]) => {
                let Some(l) = self.links.get_mut(*id) else { return err(404, "invalid_request_error", "No such payment_link.") };
                if let Some(a) = form.get("active") {
                    l["active"] = json!(a == "true");
                }
                Response::json(200, l)
            }
            ("GET", ["v1", "checkout", "sessions"]) => {
                let link = r.q("payment_link").unwrap_or("");
                let status = r.q("status");
                let data = self.sessions.iter().filter(|s| s["payment_link"] == link && status.is_none_or(|st| s["status"] == st)).cloned().collect();
                list(data, "/v1/checkout/sessions")
            }
            ("GET", ["v1", "payment_intents", id]) => {
                let Some(pi) = self.intents.get(*id).cloned() else { return err(404, "invalid_request_error", "No such payment_intent.") };
                let expand = r.query.iter().any(|(k, v)| k.starts_with("expand") && v == "latest_charge.balance_transaction");
                let mut out = pi.clone();
                if !expand {
                    out["latest_charge"] = pi["latest_charge"]["id"].clone();
                }
                Response::json(200, &out)
            }
            ("GET", ["v1", "refunds"]) => {
                let pi = r.q("payment_intent").unwrap_or("");
                list(self.refunds.iter().filter(|x| x["payment_intent"] == pi).cloned().collect(), "/v1/refunds")
            }
            _ => err(404, "invalid_request_error", "Unrecognized request URL (stand-in)."),
        }
    }

    /// A card payment through a link: a complete session, its payment intent and charge with the
    /// fee on the balance transaction. Returns the payment intent id.
    pub fn pay(&mut self, link: &str, fee: Option<i64>, at: i64) -> Result<String, String> {
        let l = self.links.get(link).cloned().ok_or("no such link")?;
        if l["active"] != true {
            return Err("the link is switched off".into());
        }
        let paid = self.sessions.iter().filter(|s| s["payment_link"] == link).count() as i64;
        if l["limit"].as_i64().is_some_and(|n| paid >= n) {
            return Err("the link has been used".into());
        }
        let amount = l["amount"].as_i64().unwrap_or(0);
        let fee = fee.unwrap_or((amount * 29 + 500) / 1000 + 30);
        let (cs, pi, ch, txn) = (self.id("cs"), self.id("pi"), self.id("ch"), self.id("txn"));
        self.intents.insert(
            pi.clone(),
            json!({ "id": pi, "object": "payment_intent", "amount": amount, "amount_received": amount, "currency": "usd", "status": "succeeded", "created": at,
                "latest_charge": { "id": ch, "object": "charge", "amount": amount, "balance_transaction": { "id": txn, "object": "balance_transaction", "amount": amount, "fee": fee, "net": amount - fee } } }),
        );
        self.sessions.push(json!({ "id": cs, "object": "checkout.session", "payment_link": link, "status": "complete", "payment_status": "paid", "amount_total": amount, "currency": "usd", "payment_intent": pi, "created": at, "metadata": l["metadata"] }));
        Ok(pi)
    }

    fn control(&mut self, what: &str, r: &Request) -> Response {
        let b = r.json().unwrap_or(Value::Null);
        let at = b["at"].as_i64().unwrap_or_else(|| std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0));
        match (r.method.as_str(), what) {
            ("POST", "pay") => match self.pay(b["link"].as_str().unwrap_or(""), b["fee"].as_i64(), at) {
                Ok(pi) => Response::json(200, &json!({ "payment_intent": pi })),
                Err(e) => Response::json(400, &json!({ "error": e })),
            },
            ("POST", "refund") => {
                let pi = b["payment_intent"].as_str().unwrap_or("").to_string();
                if !self.intents.contains_key(&pi) {
                    return Response::json(400, &json!({ "error": "no such payment intent" }));
                }
                let id = self.id("re");
                self.refunds.push(json!({ "id": id, "object": "refund", "amount": b["amount"].as_i64().unwrap_or(0), "currency": "usd", "payment_intent": pi, "status": "succeeded", "created": at }));
                Response::json(200, &json!({ "refund": id }))
            }
            ("POST", "fail") => {
                self.fail = b["status"].as_u64().map(|c| c as u16);
                Response::json(200, &json!({}))
            }
            ("GET", "links") => Response::json(200, &json!(self.links.values().cloned().collect::<Vec<_>>())),
            ("GET", "requests") => Response::json(200, &json!(self.requests)),
            _ => Response::json(404, &json!({ "error": "unknown control" })),
        }
    }
}

impl FakeStripe {
    pub fn start(secret: &str) -> FakeStripe {
        let state = Arc::new(Mutex::new(StripeState { secret: secret.into(), ..Default::default() }));
        let s = state.clone();
        let http = HttpServer::start(Arc::new(move |r: &Request| lk(&s).answer(r)));
        lk(&state).base = http.url();
        FakeStripe { http, state }
    }

    /// The API address the connector is pointed at.
    pub fn base_url(&self) -> String {
        self.http.url()
    }
}
