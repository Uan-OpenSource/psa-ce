//! A fake IMAP4rev1 mailbox (RFC 3501), plain TCP on 127.0.0.1, enough for the PSA's intake:
//! the `* OK` greeting, CAPABILITY, LOGIN (quoted strings; a wrong pair is `NO
//! [AUTHENTICATIONFAILED]`), SELECT (EXISTS, `[UIDVALIDITY n]`, `[UIDNEXT n]`), `UID SEARCH UID
//! a:*`, `UID FETCH n (UID RFC822.SIZE BODY.PEEK[])` with the message as a `{size}` literal,
//! NOOP and LOGOUT. Messages are only read, never marked or removed. A control HTTP server adds
//! messages, changes UIDVALIDITY and makes the server refuse or hang up, for the tests.

use crate::{lk, HttpServer, Request, Response};
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

#[derive(Default)]
pub struct ImapState {
    pub user: String,
    pub password: String,
    pub folder: String,
    pub uidvalidity: u32,
    pub next_uid: u32,
    /// (uid, raw message)
    pub messages: Vec<(u32, Vec<u8>)>,
    /// Commands as received (LOGIN's password replaced).
    pub commands: Vec<String>,
    /// Answer every command with `NO` (a mailbox the server refuses).
    pub refuse: bool,
}

impl ImapState {
    pub fn add(&mut self, raw: &[u8]) -> u32 {
        let uid = self.next_uid;
        self.next_uid += 1;
        self.messages.push((uid, raw.to_vec()));
        uid
    }
}

pub struct FakeImap {
    pub addr: String,
    pub control: HttpServer,
    pub state: Arc<Mutex<ImapState>>,
    stop: Arc<AtomicBool>,
}

/// The next IMAP token: an atom, or a quoted string with \" and \\ escapes.
fn token(s: &str) -> (String, &str) {
    let s = s.trim_start();
    if let Some(rest) = s.strip_prefix('"') {
        let mut out = String::new();
        let mut chars = rest.char_indices();
        while let Some((i, c)) = chars.next() {
            match c {
                '\\' => {
                    if let Some((_, n)) = chars.next() {
                        out.push(n);
                    }
                }
                '"' => return (out, &rest[i + 1..]),
                _ => out.push(c),
            }
        }
        (out, "")
    } else {
        let end = s.find(' ').unwrap_or(s.len());
        (s[..end].to_string(), &s[end..])
    }
}

fn session(s: TcpStream, st: Arc<Mutex<ImapState>>) {
    let mut w = match s.try_clone() {
        Ok(w) => w,
        Err(_) => return,
    };
    let mut r = BufReader::new(s);
    let _ = w.write_all(b"* OK [CAPABILITY IMAP4rev1] PSA stand-in mailbox ready\r\n");
    let mut authed = false;
    let mut selected = false;
    loop {
        let mut line = String::new();
        match r.read_line(&mut line) {
            Ok(0) | Err(_) => return,
            Ok(_) => {}
        }
        let line = line.trim_end().to_string();
        let (tag, rest) = token(&line);
        let (cmd, rest) = token(rest);
        let cmd = cmd.to_ascii_uppercase();
        {
            let mut g = lk(&st);
            let shown = if cmd == "LOGIN" { format!("{tag} LOGIN {} ****", token(rest).0) } else { line.clone() };
            g.commands.push(shown);
            if g.refuse && cmd != "LOGOUT" {
                let _ = write!(w, "{tag} NO [UNAVAILABLE] Mailbox is offline for maintenance\r\n");
                continue;
            }
        }
        let mut out = String::new();
        match cmd.as_str() {
            "CAPABILITY" => out.push_str(&format!("* CAPABILITY IMAP4rev1 AUTH=PLAIN\r\n{tag} OK CAPABILITY completed\r\n")),
            "NOOP" => out.push_str(&format!("{tag} OK NOOP completed\r\n")),
            "LOGOUT" => {
                let _ = write!(w, "* BYE Logging out\r\n{tag} OK LOGOUT completed\r\n");
                return;
            }
            "LOGIN" => {
                let (u, rest) = token(rest);
                let (p, _) = token(rest);
                let g = lk(&st);
                if u == g.user && p == g.password {
                    authed = true;
                    out.push_str(&format!("{tag} OK [CAPABILITY IMAP4rev1] Logged in\r\n"));
                } else {
                    out.push_str(&format!("{tag} NO [AUTHENTICATIONFAILED] Invalid credentials (Failure)\r\n"));
                }
            }
            _ if !authed => out.push_str(&format!("{tag} BAD Log in first\r\n")),
            "SELECT" | "EXAMINE" => {
                let (folder, _) = token(rest);
                let g = lk(&st);
                if !folder.eq_ignore_ascii_case(&g.folder) {
                    out.push_str(&format!("{tag} NO [NONEXISTENT] Unknown Mailbox: {folder}\r\n"));
                } else {
                    selected = true;
                    out.push_str(&format!(
                        "* FLAGS (\\Answered \\Flagged \\Deleted \\Seen \\Draft)\r\n* {} EXISTS\r\n* 0 RECENT\r\n* OK [UIDVALIDITY {}] UIDs valid\r\n* OK [UIDNEXT {}] Predicted next UID\r\n{tag} OK [READ-WRITE] {cmd} completed\r\n",
                        g.messages.len(),
                        g.uidvalidity,
                        g.next_uid
                    ));
                }
            }
            "UID" if selected => {
                let (sub, rest) = token(rest);
                let (set, rest) = token(rest);
                let g = lk(&st);
                match sub.to_ascii_uppercase().as_str() {
                    "SEARCH" => {
                        // `UID SEARCH UID a:*`; `*` is the highest UID, so a:* always holds the last
                        // message even when a is beyond it (as real servers answer).
                        let (range, _) = token(rest);
                        let spec = if set.eq_ignore_ascii_case("UID") { range } else { set };
                        let (lo, hi) = spec.split_once(':').unwrap_or((&spec, &spec));
                        let max = g.messages.last().map(|m| m.0).unwrap_or(0);
                        let lo: u32 = lo.parse().unwrap_or(1);
                        let hi: u32 = if hi == "*" { max } else { hi.parse().unwrap_or(max) };
                        let (lo, hi) = (lo.min(hi.max(lo)), hi.max(lo));
                        let mut hits: Vec<u32> = g.messages.iter().map(|m| m.0).filter(|u| (lo..=hi).contains(u)).collect();
                        if hits.is_empty() && spec.ends_with('*') && max > 0 {
                            hits.push(max);
                        }
                        out.push_str(&format!("* SEARCH{}\r\n{tag} OK SEARCH completed\r\n", hits.iter().map(|u| format!(" {u}")).collect::<String>()));
                    }
                    "FETCH" => {
                        let uid: u32 = set.parse().unwrap_or(0);
                        if let Some((seq, (u, raw))) = g.messages.iter().enumerate().find(|(_, m)| m.0 == uid) {
                            let _ = write!(w, "* {} FETCH (UID {u} RFC822.SIZE {} BODY[] {{{}}}\r\n", seq + 1, raw.len(), raw.len());
                            let _ = w.write_all(raw);
                            let _ = w.write_all(b")\r\n");
                        }
                        out.push_str(&format!("{tag} OK FETCH completed\r\n"));
                    }
                    _ => out.push_str(&format!("{tag} BAD Read-only stand-in\r\n")),
                }
            }
            _ => out.push_str(&format!("{tag} BAD Unknown or not allowed here\r\n")),
        }
        if w.write_all(out.as_bytes()).is_err() {
            return;
        }
    }
}

impl FakeImap {
    pub fn start(user: &str, password: &str) -> FakeImap {
        let state = Arc::new(Mutex::new(ImapState { user: user.into(), password: password.into(), folder: "INBOX".into(), uidvalidity: 1_700_000_001, next_uid: 1, ..Default::default() }));
        let l = TcpListener::bind("127.0.0.1:0").expect("a free port");
        let addr = l.local_addr().unwrap().to_string();
        let stop = Arc::new(AtomicBool::new(false));
        let (st, stp) = (state.clone(), stop.clone());
        std::thread::spawn(move || {
            for s in l.incoming() {
                if stp.load(Ordering::SeqCst) {
                    break;
                }
                if let Ok(s) = s {
                    let st = st.clone();
                    std::thread::spawn(move || session(s, st));
                }
            }
        });
        let cs = state.clone();
        let control = HttpServer::start(Arc::new(move |r: &Request| control(&cs, r)));
        FakeImap { addr, control, state, stop }
    }

    pub fn port(&self) -> u16 {
        self.addr.rsplit(':').next().and_then(|p| p.parse().ok()).unwrap_or(0)
    }

    pub fn with<T>(&self, f: impl FnOnce(&mut ImapState) -> T) -> T {
        f(&mut lk(&self.state))
    }
}

impl Drop for FakeImap {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        let _ = TcpStream::connect(&self.addr);
    }
}

fn control(st: &Arc<Mutex<ImapState>>, r: &Request) -> Response {
    let b = r.json().unwrap_or(Value::Null);
    let mut g = lk(st);
    match (r.method.as_str(), r.path.as_str()) {
        ("POST", "/_control/messages") => {
            let raw = b["raw"].as_str().unwrap_or("").replace("\r\n", "\n").replace('\n', "\r\n");
            let uid = g.add(raw.as_bytes());
            Response::json(200, &json!({ "uid": uid }))
        }
        ("POST", "/_control/uidvalidity") => {
            g.uidvalidity = b["value"].as_u64().unwrap_or(1) as u32;
            Response::json(200, &json!({ "ok": true }))
        }
        ("POST", "/_control/refuse") => {
            g.refuse = b["on"].as_bool().unwrap_or(false);
            Response::json(200, &json!({ "ok": true }))
        }
        ("GET", "/_control/commands") => Response::json(200, &json!(g.commands)),
        _ => Response::json(404, &json!({ "error": "not found" })),
    }
}
