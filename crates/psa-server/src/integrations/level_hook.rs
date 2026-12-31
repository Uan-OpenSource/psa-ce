//! Level's webhooks (#24), on a team server only and only when someone turns them on in
//! Settings > Level. A plain HTTP listener (put HTTPS in front of it, such as a reverse proxy,
//! since Level sends to an https:// address) that takes `POST /level/webhook`, checks the
//! `X-Level-Signature: sha256=<hex>` HMAC-SHA256 of the raw body with the signing secret in
//! constant time, and acts on each event once by its stable `event_id` (Level retries). Polling
//! goes on regardless: a missed or refused webhook is caught by the next check.

use super::*;
use hmac::{Hmac, KeyInit, Mac};
use serde_json::json;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};

type HmacSha256 = Hmac<sha2::Sha256>;

/// The largest webhook body taken (Level's events are a few kilobytes).
const MAX_BODY: usize = 1024 * 1024;
pub const WEBHOOK_PATH: &str = "/level/webhook";

pub(crate) struct Hook {
    listen: String,
    port: u16,
    stop: Arc<AtomicBool>,
}

impl Hook {
    fn shut(&self) {
        if !self.stop.swap(true, Ordering::SeqCst) {
            let _ = TcpStream::connect(("127.0.0.1", self.port));
        }
    }
}

/// Whether `header` ("sha256=<hex>") is the HMAC-SHA256 of `body` with `secret`. The comparison
/// is constant-time (`verify_slice`).
pub fn level_signature_ok(secret: &str, body: &[u8], header: Option<&str>) -> bool {
    let Some(hex) = header.map(str::trim).and_then(|h| h.strip_prefix("sha256=")) else { return false };
    if hex.len() != 64 || secret.is_empty() {
        return false;
    }
    let mut sig = [0u8; 32];
    for (i, b) in sig.iter_mut().enumerate() {
        match u8::from_str_radix(&hex[2 * i..2 * i + 2], 16) {
            Ok(v) => *b = v,
            Err(_) => return false,
        }
    }
    let Ok(mut mac) = HmacSha256::new_from_slice(secret.as_bytes()) else { return false };
    mac.update(body);
    mac.verify_slice(&sig).is_ok()
}

/// The signature header Level would send for `body` (tests and the stand-in use it).
pub fn level_signature(secret: &str, body: &[u8]) -> String {
    let mut mac = HmacSha256::new_from_slice(secret.as_bytes()).expect("any key length");
    mac.update(body);
    let out = mac.finalize().into_bytes();
    format!("sha256={}", out.iter().map(|b| format!("{b:02x}")).collect::<String>())
}

impl Server {
    /// Starts or stops the receiver to match the settings: on only while serving a team and
    /// turned on with a secret kept.
    pub(crate) fn level_hook_keep(&self) {
        let want = {
            let d = lk(&self.desk);
            match (d.level_settings(), d.level_secrets()) {
                (Ok((s, _, secret, _)), Ok(_)) if s.webhook_enabled && secret && self.serving.load(Ordering::Relaxed) => Some(s.webhook_listen),
                _ => None,
            }
        };
        let mut h = lk(&self.level_hook);
        if h.as_ref().map(|x| x.listen.clone()) == want {
            return;
        }
        if let Some(old) = h.take() {
            old.shut();
        }
        let Some(listen) = want else { return };
        match TcpListener::bind(&listen) {
            Ok(l) => {
                let port = l.local_addr().map(|a| a.port()).unwrap_or(0);
                let stop = Arc::new(AtomicBool::new(false));
                let (st, me) = (stop.clone(), self.me.clone());
                std::thread::spawn(move || {
                    for s in l.incoming() {
                        if st.load(Ordering::SeqCst) {
                            break;
                        }
                        let (Ok(s), Some(srv)) = (s, me.upgrade()) else { continue };
                        std::thread::spawn(move || srv.level_hook_answer(s));
                    }
                });
                eprintln!("psa-server: taking Level webhooks at http://{listen}{WEBHOOK_PATH}");
                *h = Some(Hook { listen, port, stop });
            }
            Err(e) => eprintln!("psa-server: could not listen for Level webhooks at {listen} ({e})"),
        }
    }

    /// A sentence for Settings > Level about the receiver.
    pub(crate) fn level_hook_text(&self, s: &LevelSettings) -> String {
        if !s.webhook_enabled {
            return String::new();
        }
        if !self.serving.load(Ordering::Relaxed) {
            return "Webhooks are on, but this PSA is not serving a team now, so it only checks Level on its schedule.".into();
        }
        match lk(&self.level_hook).as_ref() {
            Some(h) => format!("Taking Level's webhooks at http://{}{WEBHOOK_PATH} (put HTTPS in front of it for Level).", h.listen),
            None => format!("Not taking webhooks yet: {} could not be opened, or the server starts listening within half a minute.", s.webhook_listen),
        }
    }

    fn level_hook_answer(&self, mut s: TcpStream) {
        let _ = s.set_read_timeout(Some(Duration::from_secs(10)));
        let (code, body) = match read_post(&mut s) {
            Err(c) => (c, json!({ "error": "bad request" })),
            Ok((method, path, sig, raw)) => {
                if path != WEBHOOK_PATH {
                    (404, json!({ "error": "not found" }))
                } else if method != "POST" {
                    (405, json!({ "error": "POST only" }))
                } else {
                    let secret = lk(&self.desk).level_secrets().map(|x| x.1).unwrap_or_default();
                    if !level_signature_ok(&secret, &raw, sig.as_deref()) {
                        (401, json!({ "error": "bad signature" }))
                    } else {
                        match self.level_hook_event(&raw, now()) {
                            Ok(outcome) => (200, json!({ "ok": true, "outcome": outcome })),
                            Err(e) => (400, json!({ "error": e })),
                        }
                    }
                }
            }
        };
        let b = body.to_string();
        let _ = write!(s, "HTTP/1.1 {code} {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{b}", if code == 200 { "OK" } else { "Error" }, b.len());
    }

    /// Acts on one signed event, once per `event_id`. Returns what was done.
    pub fn level_hook_event(&self, raw: &[u8], now: Ts) -> R<String> {
        let v: Value = serde_json::from_slice(raw).map_err(|_| "The event is not JSON.".to_string())?;
        let id = v["event_id"].as_str().filter(|x| !x.is_empty()).ok_or("The event has no event_id.")?;
        let kind = v["event_type"].as_str().unwrap_or("").to_string();
        let before = self.changes();
        let outcome = {
            let mut d = lk(&self.desk);
            if d.level_webhook_seen(id)? {
                return Ok("Taken already.".into());
            }
            let resolve = d.level_settings()?.0.resolve_tickets;
            let outcome = match kind.as_str() {
                "alert_active" => {
                    let a = level::alert_of(&v["data"]);
                    match d.asset_by_external(LEVEL_SOURCE, &a.device_id)? {
                        Some((_, client)) if !a.id.is_empty() => {
                            match d.level_open_alert(&a, client, true, now)? {
                                (Some(t), new) => {
                                    let r = d.reference(d.ticket(t)?.number);
                                    if new { format!("Opened {r}.") } else { format!("Already open as {r}.") }
                                }
                                _ => "Below the minimum severity: recorded, no ticket.".into(),
                            }
                        }
                        _ => {
                            self.level_soon.store(true, Ordering::Relaxed);
                            "The device is not known yet; the next check opens the ticket.".into()
                        }
                    }
                }
                "alert_resolved" => {
                    let a = level::alert_of(&v["data"]);
                    if d.level_resolve_alert(&a, resolve, now)? { "Resolved.".into() } else { "No open ticket for that alert.".into() }
                }
                k if k.starts_with("device_") || k.starts_with("group_") => {
                    self.level_soon.store(true, Ordering::Relaxed);
                    "Noted; the next check brings it in.".into()
                }
                _ => "Not an event the PSA uses.".into(),
            };
            d.level_webhook_record(id, &kind, &outcome, now)?;
            outcome
        };
        if self.changes() != before {
            self.publish("level-webhook");
        }
        Ok(outcome)
    }
}

/// (method, path, X-Level-Signature, raw body), or the status to answer with.
fn read_post(s: &mut TcpStream) -> Result<(String, String, Option<String>, Vec<u8>), u16> {
    let mut r = BufReader::new(s.try_clone().map_err(|_| 400u16)?);
    let mut line = String::new();
    r.read_line(&mut line).map_err(|_| 400u16)?;
    let mut parts = line.split_whitespace();
    let method = parts.next().ok_or(400u16)?.to_string();
    let path = parts.next().ok_or(400u16)?.split('?').next().unwrap_or("").to_string();
    let (mut len, mut sig) = (0usize, None);
    for _ in 0..100 {
        let mut h = String::new();
        if r.read_line(&mut h).map_err(|_| 400u16)? == 0 {
            break;
        }
        let h = h.trim_end();
        if h.is_empty() {
            break;
        }
        if let Some((k, v)) = h.split_once(':') {
            match k.trim().to_ascii_lowercase().as_str() {
                "content-length" => len = v.trim().parse().map_err(|_| 400u16)?,
                "x-level-signature" => sig = Some(v.trim().to_string()),
                "transfer-encoding" => return Err(411),
                _ => {}
            }
        }
    }
    if len > MAX_BODY {
        return Err(413);
    }
    let mut body = vec![0u8; len];
    r.read_exact(&mut body).map_err(|_| 400u16)?;
    Ok((method, path, sig, body))
}

impl Drop for Hook {
    fn drop(&mut self) {
        self.shut();
    }
}
