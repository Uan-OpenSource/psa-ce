//! Stripe (#43), the first Payments connector. Card payments without card data in the PSA:
//! - A finalized invoice with money owed gets a Stripe **payment link** for its open balance
//!   (`POST /v1/prices`, then `POST /v1/payment_links` limited to one completed payment, the
//!   invoice id in its metadata). The link goes in the invoice email and on the PDF. A new
//!   balance (part paid, credited) gets a new link and the old one is switched off in Stripe.
//! - The server **polls** (no webhook: a desktop PSA is not reachable from the internet): each
//!   active link's completed checkout sessions (`GET /v1/checkout/sessions?payment_link=..&
//!   status=complete`), each paid one recorded once as a card payment on the invoice with Stripe's
//!   fee (`GET /v1/payment_intents/{id}?expand[]=latest_charge.balance_transaction`); the link is
//!   then switched off. Refunds of card payments from the last 180 days (`GET /v1/refunds?
//!   payment_intent=..`) are recorded once each.
//! - Starts switched off; needs a secret key (test or live) kept on the server.

use super::level::{http_agent, read_json, ApiError, HttpResult};
use super::*;
use psa_store::CardOutcome;
use serde_json::Value;

pub(crate) struct Stripe;

pub(crate) const ID: &str = "stripe";

struct Api {
    base: String,
    key: String,
    agent: ureq::Agent,
}

pub(super) fn answer(r: HttpResult) -> Result<Value, ApiError> {
    match r {
        Ok(resp) if resp.status().as_u16() >= 400 => {
            let code = resp.status().as_u16();
            let v = read_json(resp).unwrap_or(Value::Null);
            let msg = v["error"]["message"].as_str().unwrap_or("no reason given").to_string();
            let sentence = match code {
                401 => "Stripe refused the secret key. Paste the key again in Settings > Stripe (it starts with sk_test_ or sk_live_, or rk_ for a restricted key).".to_string(),
                403 => format!("The Stripe key may not do this ({msg}). Give the restricted key write access to Prices and Payment Links and read access to Checkout Sessions, Payment Intents and Refunds."),
                429 => "Stripe asked the PSA to slow down. It tries again later.".to_string(),
                c if c >= 500 => format!("Stripe had a problem on its side ({c}). It tries again later."),
                c => format!("Stripe refused the request ({c}: {msg})."),
            };
            Err(ApiError { status: Some(code), sentence })
        }
        Ok(resp) => read_json(resp).map_err(|e| ApiError { status: None, sentence: format!("Stripe answered something the PSA could not read ({e}).") }),
        Err(e) => Err(ApiError { status: None, sentence: format!("Stripe could not be reached ({e}). Check the internet connection.") }),
    }
}

impl Api {
    fn of(srv: &Server) -> R<Api> {
        let (v, _) = Stripe.values(srv)?;
        let key = lk(&srv.desk).integration_secret(ID, "secret_key")?;
        if key.trim().is_empty() {
            return Err("Stripe is not set up: paste the secret key in Settings > Stripe.".into());
        }
        let base = clean_api_url(v.get("base_url").map(String::as_str).unwrap_or("https://api.stripe.com"), "Stripe")?;
        Ok(Api { base, key, agent: http_agent() })
    }
    fn get(&self, path: &str, query: &[(&str, &str)]) -> R<Value> {
        let mut req = self.agent.get(&format!("{}{path}", self.base)).header("Authorization", &format!("Bearer {}", self.key));
        for (k, v) in query {
            req = req.query(k, v);
        }
        answer(req.call()).map_err(|e| e.sentence)
    }
    fn post(&self, path: &str, form: &[(&str, &str)]) -> R<Value> {
        answer(self.agent.post(&format!("{}{path}", self.base)).header("Authorization", &format!("Bearer {}", self.key)).send_form(form.iter().copied())).map_err(|e| e.sentence)
    }
}

/// The text added to an invoice email and PDF when it has a link.
pub(crate) fn pay_line(url: &str) -> String {
    format!("Pay by card online: {url}")
}

/// Is Stripe switched on and set up?
pub(crate) fn ready(srv: &Server) -> bool {
    Stripe.enabled(srv).unwrap_or(false) && Stripe.configured(srv).unwrap_or(false)
}

/// The invoice's payment link for its open balance: the one kept when the amount still matches,
/// else a new one (the old one switched off in Stripe). Never holds the desk during a request.
pub(crate) fn ensure_link(srv: &Server, invoice_id: Id, now: Ts) -> R<String> {
    if !ready(srv) {
        return Err("Card payments are off: switch Stripe on and paste its secret key in Settings > Stripe.".into());
    }
    let (amount, existing, number) = {
        let d = lk(&srv.desk);
        let amount = d.payment_link_amount(invoice_id)?;
        (amount, d.payment_link(invoice_id)?, d.invoice_summary(invoice_id)?.number.unwrap_or_default())
    };
    if let Some(l) = &existing {
        if l.amount == amount {
            return Ok(l.url.clone());
        }
    }
    let api = Api::of(srv)?;
    let amount_s = amount.to_string();
    let name = format!("Invoice {number}");
    let price = api.post("/v1/prices", &[("unit_amount", &amount_s), ("currency", "usd"), ("product_data[name]", &name)])?;
    let price_id = price["id"].as_str().ok_or("Stripe made the price without an id.")?.to_string();
    let inv_s = invoice_id.to_string();
    let link = api.post(
        "/v1/payment_links",
        &[
            ("line_items[0][price]", &price_id),
            ("line_items[0][quantity]", "1"),
            ("metadata[psa_invoice_id]", &inv_s),
            ("metadata[psa_invoice_number]", &number),
            ("restrictions[completed_sessions][limit]", "1"),
        ],
    )?;
    let (lid, url) = (link["id"].as_str().unwrap_or("").to_string(), link["url"].as_str().unwrap_or("").to_string());
    if lid.is_empty() || url.is_empty() {
        return Err("Stripe made the payment link without an address.".into());
    }
    if let Some(old) = existing {
        // The old amount is out of date: switch its link off in Stripe too (best effort).
        let _ = api.post(&format!("/v1/payment_links/{}", old.link_id), &[("active", "false")]);
    }
    lk(&srv.desk).add_payment_link(invoice_id, &lid, &url, amount, now)?;
    Ok(url)
}

impl Stripe {
    /// One pass: paid links, then refunds. Returns (payments, refunds, problems).
    fn poll(&self, srv: &Server, now: Ts, write: bool) -> R<(i64, i64, Vec<String>)> {
        let api = Api::of(srv)?;
        let links = lk(&srv.desk).active_payment_links()?;
        let (mut paid, mut refunds, mut problems) = (0, 0, vec![]);
        for l in links {
            let sessions = api.get("/v1/checkout/sessions", &[("payment_link", &l.link_id), ("status", "complete"), ("limit", "100")])?;
            for s in sessions["data"].as_array().cloned().unwrap_or_default() {
                if s["payment_status"] != "paid" {
                    continue;
                }
                let (sid, pi) = (s["id"].as_str().unwrap_or(""), s["payment_intent"].as_str().unwrap_or(""));
                if sid.is_empty() || pi.is_empty() {
                    continue;
                }
                let intent = api.get(&format!("/v1/payment_intents/{pi}"), &[("expand[]", "latest_charge.balance_transaction")])?;
                let amount = intent["amount_received"].as_i64().unwrap_or(0);
                let fee = intent["latest_charge"]["balance_transaction"]["fee"].as_i64().unwrap_or(0);
                let at = intent["created"].as_i64().or(s["created"].as_i64()).unwrap_or(now);
                if amount <= 0 {
                    continue;
                }
                if !write {
                    paid += 1;
                    continue;
                }
                match lk(&srv.desk).record_card_payment(&l.link_id, sid, pi, amount, fee, at, now)? {
                    CardOutcome::Recorded(_) => {
                        paid += 1;
                        let _ = api.post(&format!("/v1/payment_links/{}", l.link_id), &[("active", "false")]);
                    }
                    CardOutcome::Known => {}
                    CardOutcome::Refused(why) => problems.push(why),
                }
            }
        }
        let recent = lk(&srv.desk).recent_card_payments(now)?;
        for (cp, pi) in recent {
            let list = api.get("/v1/refunds", &[("payment_intent", &pi), ("limit", "100")])?;
            for r in list["data"].as_array().cloned().unwrap_or_default() {
                if r["status"] != "succeeded" {
                    continue;
                }
                let (rid, amount, at) = (r["id"].as_str().unwrap_or(""), r["amount"].as_i64().unwrap_or(0), r["created"].as_i64().unwrap_or(now));
                if rid.is_empty() {
                    continue;
                }
                if !write {
                    refunds += 1;
                    continue;
                }
                if lk(&srv.desk).record_card_refund(cp, rid, amount, at, now)? {
                    refunds += 1;
                }
            }
        }
        Ok((paid, refunds, problems))
    }
}

fn plural(n: i64, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

impl Connector for Stripe {
    fn info(&self) -> ConnectorInfo {
        ConnectorInfo {
            id: ID,
            name: "Stripe".into(),
            category: IntegrationCategory::Payments,
            description: "Card payments: a Stripe payment link in each invoice email and PDF; payments, fees and refunds recorded on the invoice. No card data in the PSA.".into(),
            fields: vec![
                FieldSpec::new("base_url", "API address", FieldKind::Url).required().default("https://api.stripe.com"),
                FieldSpec::new("secret_key", "Secret key", FieldKind::Secret).required(),
                FieldSpec::new("poll_minutes", "Minutes between checks", FieldKind::Number { min: 5, max: 1440 }).default("10"),
            ],
            interval_field: Some("poll_minutes".into()),
            interval_default: 10,
            mapping: None,
            dry_run: true,
            on_by_default: false,
        }
    }

    fn test(&self, srv: &Server) -> R<String> {
        let api = Api::of(srv)?;
        let b = api.get("/v1/balance", &[])?;
        let mode = if b["livemode"] == true { "live mode: real cards are charged" } else { "test mode: no real money moves" };
        Ok(format!("Connected to Stripe ({mode}). Nothing was changed."))
    }

    fn check(&self, srv: &Server, now: Ts) -> R<String> {
        let (paid, refunds, problems) = self.poll(srv, now, true)?;
        let mut s = format!("{} recorded, {} recorded.", plural(paid, "card payment", "card payments"), plural(refunds, "refund", "refunds"));
        if !problems.is_empty() {
            return Err(format!("{s} {}", problems.join(" ")));
        }
        s = s.replacen(" recorded, ", ", ", 1);
        Ok(s)
    }

    fn dry_run(&self, srv: &Server, now: Ts) -> R<String> {
        let (paid, refunds, _) = self.poll(srv, now, false)?;
        Ok(format!("Dry run, nothing changed: Stripe holds {} and {} for this PSA's links (new or already recorded).", plural(paid, "paid session", "paid sessions"), plural(refunds, "refund", "refunds")))
    }

    fn notes(&self, _srv: &Server) -> Vec<String> {
        vec![
            "Payments are found by checking Stripe every few minutes; no webhook is needed, so the PSA need not be reachable from the internet.".into(),
            "Secret key: sk_test_ (use it until you are ready: test cards never move money), sk_live_, or a restricted rk_ key with write access to Prices and Payment Links and read access to Checkout Sessions, Payment Intents and Refunds.".into(),
        ]
    }
}
