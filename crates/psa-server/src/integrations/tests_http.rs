//! How the outside-service clients treat HTTP: statuses, error bodies, redirects, what is sent,
//! and how big an answer may be. Against a local stand-in only.

use super::level::{http_agent, json_answer, ApiError};
use super::stripe::answer;
use psa_standin::{HttpServer, Request, Response};
use std::io::Write;
use std::sync::{Arc, Mutex};

/// A server giving `status` and `body` to everything, and the requests it saw.
fn serve(status: u16, body: &str) -> (HttpServer, Arc<Mutex<Vec<Request>>>) {
    let (body, seen) = (body.to_string(), Arc::new(Mutex::new(vec![])));
    let log = seen.clone();
    let h = HttpServer::start(Arc::new(move |r: &Request| {
        log.lock().unwrap().push(r.clone());
        Response::text(status, &body)
    }));
    (h, seen)
}

fn level_like(status: u16, body: &str) -> (Result<serde_json::Value, ApiError>, String) {
    let (h, _) = serve(status, body);
    let url = h.url();
    let r = json_answer("Level", &url, http_agent().get(&url).call());
    (r, url)
}

fn stripe_like(status: u16, body: &str) -> Result<serde_json::Value, ApiError> {
    let (h, _) = serve(status, body);
    answer(http_agent().get(&h.url()).call())
}

fn failed(status: u16, body: &str) -> (Option<u16>, String, String) {
    let (r, url) = level_like(status, body);
    let e = r.unwrap_err();
    (e.status, e.sentence, url)
}

#[test]
fn an_error_status_keeps_its_code_and_the_detail_from_the_body() {
    for body in [r#"{"error":"why not"}"#, r#"{"errors":["why not"]}"#, r#"{"error_description":"why not"}"#, r#"{"message":"why not"}"#, "why not"] {
        let (status, s, url) = failed(404, body);
        assert_eq!((status, s), (Some(404), format!("Level answered 404 at {url} (why not).")), "{body}");
    }
    let long = "x".repeat(500);
    let (_, s, url) = failed(400, &long);
    assert_eq!(s, format!("Level answered 400 at {url} ({}).", "x".repeat(120)));
    assert_eq!(failed(401, r#"{"error":"Access denied"}"#).1, "Level refused the API key (Access denied). Check the key in Settings > Level.");
    assert!(failed(403, "").1.starts_with("Level says the key may not read this ()."));
    assert_eq!(failed(429, "").1, "Level asked the PSA to slow down (429). It tries again at the next check.");
    assert_eq!(failed(503, "<html>").1, "Level had a problem on its side (503). It tries again at the next check.");
}

#[test]
fn a_good_status_must_hold_json() {
    assert_eq!(level_like(200, r#"{"a":1}"#).0.unwrap()["a"], 1);
    assert_eq!(level_like(201, "[1]").0.unwrap()[0], 1);
    for body in ["<html>", ""] {
        let e = level_like(200, body).0.unwrap_err();
        assert_eq!(e.status, None);
        assert!(e.sentence.starts_with("Level answered something the PSA could not read (Failed to read JSON: "), "{}", e.sentence);
    }
    assert!(stripe_like(200, "<html>").unwrap_err().sentence.starts_with("Stripe answered something the PSA could not read (Failed to read JSON: "));
}

#[test]
fn a_big_answer_is_read_whole() {
    let big = format!(r#"{{"a":"{}"}}"#, "x".repeat(11 * 1024 * 1024));
    assert_eq!(level_like(200, &big).0.unwrap()["a"].as_str().unwrap().len(), 11 * 1024 * 1024);
}

#[test]
fn stripe_errors_read_as_sentences() {
    let s = |status, body| {
        let e = stripe_like(status, body).unwrap_err();
        assert_eq!(e.status, Some(status));
        e.sentence
    };
    let body = r#"{"error":{"message":"no such thing"}}"#;
    assert!(s(401, body).starts_with("Stripe refused the secret key."));
    assert!(s(403, body).starts_with("The Stripe key may not do this (no such thing)."));
    assert_eq!(s(429, body), "Stripe asked the PSA to slow down. It tries again later.");
    assert_eq!(s(502, body), "Stripe had a problem on its side (502). It tries again later.");
    assert_eq!(s(400, body), "Stripe refused the request (400: no such thing).");
    assert_eq!(s(402, "not json"), "Stripe refused the request (402: no reason given).");
}

/// A redirect is never followed: the key must not travel to another address.
#[test]
fn redirects_are_not_followed() {
    let (target, seen) = serve(200, "{}");
    for (status, body, ok) in [(301, "{}", true), (302, "", false), (307, r#"{"a":1}"#, true)] {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", l.local_addr().unwrap());
        let to = target.url();
        let t = std::thread::spawn(move || {
            let mut c = l.accept().unwrap().0;
            psa_standin::read_request(&mut c).unwrap();
            write!(c, "HTTP/1.1 {status} Moved\r\nLocation: {to}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
        });
        let r = json_answer("Level", &url, http_agent().get(&url).header("Authorization", "secret").call());
        t.join().unwrap();
        assert_eq!(r.is_ok(), ok, "{status}");
    }
    assert!(seen.lock().unwrap().is_empty());
}

#[test]
fn a_service_that_is_not_there_has_no_status() {
    let url = "http://127.0.0.1:9";
    let e = json_answer("Level", url, http_agent().get(url).call()).unwrap_err();
    assert_eq!(e.status, None);
    assert!(e.sentence.starts_with("Level could not be reached at http://127.0.0.1:9 ("), "{}", e.sentence);
    let e = answer(http_agent().get(url).call()).unwrap_err();
    assert_eq!(e.status, None);
    assert!(e.sentence.starts_with("Stripe could not be reached (") && e.sentence.ends_with("). Check the internet connection."), "{}", e.sentence);
}

#[test]
fn headers_queries_and_forms_arrive_as_given() {
    let (h, seen) = serve(200, "{}");
    let odd = "a b+c&d=e/f?g#h%i[0]é";
    let url = format!("{}/v1/x?fields=%2A", h.url());
    http_agent().get(&url).header("Authorization", "Bearer k").header("Accept", "application/json").query("expand[]", odd).query("limit", "100").call().unwrap();
    http_agent().post(&url).header("Authorization", "Bearer k").send_form([("line_items[0][price]", odd), ("active", "false")]).unwrap();
    let seen = seen.lock().unwrap();
    let (g, p) = (&seen[0], &seen[1]);
    assert_eq!((g.method.as_str(), g.path.as_str()), ("GET", "/v1/x"));
    assert_eq!((g.header("authorization"), g.header("accept")), (Some("Bearer k"), Some("application/json")));
    assert_eq!((g.q("fields"), g.q("expand[]"), g.q("limit")), (Some("*"), Some(odd), Some("100")));
    assert_eq!((p.method.as_str(), p.q("fields")), ("POST", Some("*")));
    assert_eq!(p.header("content-type"), Some("application/x-www-form-urlencoded"));
    assert_eq!(p.form(), vec![("line_items[0][price]".to_string(), odd.to_string()), ("active".to_string(), "false".to_string())]);
}

/// The limits no quick test can reach by waiting.
#[test]
fn the_client_has_its_limits() {
    use std::time::Duration;
    let agent = http_agent();
    let c = agent.config();
    let t = c.timeouts();
    assert_eq!((t.connect, t.global), (Some(Duration::from_secs(10)), Some(Duration::from_secs(30))));
    assert_eq!(c.max_redirects(), 0);
    assert!(c.proxy().is_none() && !c.http_status_as_error());
}

/// TLS is set up (ring, the public web roots) and a certificate nobody vouches for is refused.
#[test]
fn an_unknown_certificate_is_refused() {
    let key = rcgen::KeyPair::generate().unwrap();
    let cert = rcgen::CertificateParams::new(vec!["127.0.0.1".to_string()]).unwrap().self_signed(&key).unwrap();
    let cfg = rustls::ServerConfig::builder_with_provider(crate::net::provider())
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(vec![cert.der().clone()], rustls::pki_types::PrivatePkcs8KeyDer::from(key.serialize_der()).into())
        .unwrap();
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("https://{}", l.local_addr().unwrap());
    let t = std::thread::spawn(move || {
        let mut c = l.accept().unwrap().0;
        let mut tls = rustls::ServerConnection::new(Arc::new(cfg)).unwrap();
        while tls.is_handshaking() && tls.complete_io(&mut c).is_ok() {}
    });
    let e = json_answer("Level", &url, http_agent().get(&url).call()).unwrap_err();
    t.join().unwrap();
    assert!(e.status.is_none() && e.sentence.to_lowercase().contains("certificate"), "{}", e.sentence);
}
