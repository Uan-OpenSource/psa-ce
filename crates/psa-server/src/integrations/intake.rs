//! Email intake (#23) on the server: a small IMAP4rev1 client (TLS by rustls with the public web
//! roots, or plain only to this computer), the check the schedule runs (every 2 minutes by
//! default), the commands behind Settings > Email intake, the Unsorted list and ticket
//! attachments. The mailbox is only read: messages are fetched with BODY.PEEK (left unread) and
//! never moved or deleted. The password never leaves the server. Microsoft 365 and Gmail sign-in
//! (OAuth) come later; today it is IMAP with a password or an app password.

use super::*;
use psa_store::{IntakeOutcome, UnsortedMail};
use rustls::pki_types::ServerName;
use rustls::{ClientConfig, ClientConnection, StreamOwned};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};

trait Stream: Read + Write + Send {}
impl<T: Read + Write + Send> Stream for T {}

/// One IMAP connection.
pub(crate) struct Imap {
    r: BufReader<Box<dyn Stream>>,
    n: u32,
    what: String,
}

/// An IMAP failure, in a sentence for the screens.
fn fail(what: &str, e: impl std::fmt::Display) -> String {
    format!("The mailbox at {what} could not be reached ({e}). Check the server name, port and security in Settings > Email intake.")
}

/// `s` as an IMAP quoted string.
fn quoted(s: &str) -> Result<String, String> {
    if s.contains(['\r', '\n', '\0']) {
        return Err("The user name, password and folder cannot hold line breaks.".into());
    }
    Ok(format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\"")))
}

impl Imap {
    #[allow(deprecated)] // the ring provider, as for the team server's TLS (net.rs)
    pub(crate) fn connect(s: &IntakeSettings) -> Result<Imap, String> {
        let what = format!("{}:{}", s.host, s.port);
        let addr = (s.host.as_str(), s.port as u16).to_socket_addrs().map_err(|e| fail(&what, e))?.next().ok_or_else(|| fail(&what, "no such address"))?;
        let tcp = TcpStream::connect_timeout(&addr, Duration::from_secs(10)).map_err(|e| fail(&what, e))?;
        tcp.set_read_timeout(Some(Duration::from_secs(30))).ok();
        tcp.set_write_timeout(Some(Duration::from_secs(30))).ok();
        let stream: Box<dyn Stream> = match s.security {
            ImapSecurity::Plain => {
                if !addr.ip().is_loopback() {
                    return Err("Plain IMAP is only allowed to this computer; choose TLS.".into());
                }
                Box::new(tcp)
            }
            ImapSecurity::Tls => {
                let mut roots = rustls::RootCertStore::empty();
                roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
                let cfg = ClientConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
                    .with_safe_default_protocol_versions()
                    .map_err(|e| fail(&what, e))?
                    .with_root_certificates(roots)
                    .with_no_client_auth();
                let name = ServerName::try_from(s.host.clone()).map_err(|_| format!("{} is not a server name TLS can check.", s.host))?;
                let conn = ClientConnection::new(Arc::new(cfg), name).map_err(|e| fail(&what, e))?;
                Box::new(StreamOwned::new(conn, tcp))
            }
        };
        let mut imap = Imap { r: BufReader::new(stream), n: 0, what };
        let greet = imap.line().map_err(|e| if e.contains("certificate") { format!("The mailbox at {}'s certificate is not trusted ({e}).", imap.what) } else { e })?;
        if !greet.starts_with("* OK") && !greet.starts_with("* PREAUTH") {
            return Err(format!("{} did not answer like an IMAP server (\"{}\").", imap.what, greet.chars().take(80).collect::<String>()));
        }
        Ok(imap)
    }

    fn line(&mut self) -> Result<String, String> {
        let mut l = String::new();
        match self.r.read_line(&mut l) {
            Ok(0) => Err(format!("The mailbox at {} closed the connection.", self.what)),
            Ok(_) => Ok(l.trim_end_matches(['\r', '\n']).to_string()),
            Err(e) => Err(fail(&self.what, e)),
        }
    }

    /// Sends a command; returns the untagged lines and the literals that came with it.
    fn cmd(&mut self, c: &str, max_literal: usize) -> Result<(Vec<String>, Vec<Option<Vec<u8>>>), String> {
        self.n += 1;
        let tag = format!("p{}", self.n);
        let w = self.r.get_mut();
        w.write_all(format!("{tag} {c}\r\n").as_bytes()).and_then(|_| w.flush()).map_err(|e| fail(&self.what, e))?;
        let (mut lines, mut lits) = (vec![], vec![]);
        loop {
            let l = self.line()?;
            if let Some(rest) = l.strip_prefix(&format!("{tag} ")) {
                if rest.starts_with("OK") {
                    return Ok((lines, lits));
                }
                return Err(rest.to_string());
            }
            // A literal: `{n}` at the end of the line, then n bytes.
            if l.ends_with('}') {
                if let Some(n) = l.rfind('{').and_then(|i| l[i + 1..l.len() - 1].parse::<usize>().ok()) {
                    if n > max_literal {
                        std::io::copy(&mut (&mut self.r).take(n as u64), &mut std::io::sink()).map_err(|e| fail(&self.what, e))?;
                        lits.push(None);
                    } else {
                        let mut buf = vec![0u8; n];
                        self.r.read_exact(&mut buf).map_err(|e| fail(&self.what, e))?;
                        lits.push(Some(buf));
                    }
                }
            }
            lines.push(l);
        }
    }

    pub(crate) fn login(&mut self, user: &str, password: &str) -> Result<(), String> {
        self.cmd(&format!("LOGIN {} {}", quoted(user)?, quoted(password)?), 0)
            .map(|_| ())
            .map_err(|e| format!("The mailbox refused the user name or password ({}). Check them in Settings > Email intake; Microsoft 365 and Gmail need IMAP turned on and an app password.", e.trim()))
    }

    /// (UIDVALIDITY, number of messages).
    pub(crate) fn select(&mut self, folder: &str) -> Result<(i64, i64), String> {
        let (lines, _) = self.cmd(&format!("EXAMINE {}", quoted(folder)?), 0).map_err(|e| format!("The mailbox has no folder \"{folder}\" ({}).", e.trim()))?;
        let mut v = None;
        let mut exists = 0;
        for l in &lines {
            if let Some(i) = l.find("[UIDVALIDITY ") {
                v = l[i + 13..].split(']').next().and_then(|x| x.trim().parse().ok());
            }
            if l.ends_with(" EXISTS") {
                exists = l.split_whitespace().nth(1).and_then(|x| x.parse().ok()).unwrap_or(0);
            }
        }
        Ok((v.ok_or_else(|| format!("{} did not give the folder's UIDVALIDITY.", self.what))?, exists))
    }

    /// UIDs above `after`, lowest first.
    pub(crate) fn uids_after(&mut self, after: i64) -> Result<Vec<i64>, String> {
        let (lines, _) = self.cmd(&format!("UID SEARCH UID {}:*", after + 1), 0).map_err(|e| format!("The mailbox could not list its messages ({}).", e.trim()))?;
        let mut v: Vec<i64> = lines.iter().filter_map(|l| l.strip_prefix("* SEARCH")).flat_map(|x| x.split_whitespace().filter_map(|n| n.parse().ok()).collect::<Vec<i64>>()).filter(|u| *u > after).collect();
        v.sort_unstable();
        v.dedup();
        Ok(v)
    }

    /// The whole message, unread flag untouched; None when larger than the limit.
    pub(crate) fn fetch(&mut self, uid: i64) -> Result<Option<Vec<u8>>, String> {
        let (_, lits) = self.cmd(&format!("UID FETCH {uid} (UID RFC822.SIZE BODY.PEEK[])"), INTAKE_MESSAGE_MAX).map_err(|e| format!("The mailbox could not give message {uid} ({}).", e.trim()))?;
        Ok(lits.into_iter().next().flatten())
    }

    pub(crate) fn logout(mut self) {
        let _ = self.cmd("LOGOUT", 0);
    }
}

fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

impl Server {
    fn intake_open(&self) -> R<(Imap, IntakeSettings, Option<i64>, Option<i64>)> {
        let (s, uv, last, pw) = {
            let d = lk(&self.desk);
            let (s, _, _, uv, last) = d.intake_settings()?;
            (s, uv, last, d.intake_password()?)
        };
        if s.host.is_empty() || s.username.is_empty() || pw.is_empty() {
            return Err("Email intake is not set up: give the mail server, user name and password in Settings > Email intake.".into());
        }
        let mut imap = Imap::connect(&s)?;
        imap.login(&s.username, &pw)?;
        Ok((imap, s, uv, last))
    }


    /// One check of the mailbox, recorded with its time and outcome. Never two at once.
    pub fn intake_poll(&self, now: Ts) -> R<String> {
        if self.intake_busy.swap(true, Ordering::SeqCst) {
            return Err("The mailbox is being checked right now; look again in a moment.".into());
        }
        let before = self.changes();
        let r = self.intake_poll_inner(now);
        let _ = lk(&self.desk).intake_record_try(&r, now);
        self.intake_busy.store(false, Ordering::SeqCst);
        if self.changes() != before {
            self.publish("intake");
        }
        r
    }

    fn intake_poll_inner(&self, now: Ts) -> R<String> {
        let (mut imap, s, uv, last) = self.intake_open()?;
        let (validity, exists) = imap.select(&s.folder)?;
        // The first check (or a mailbox whose UIDs were renumbered with nothing read yet) starts
        // from now: mail already there is left alone. Renumbered after reading: read again from
        // the start; the processed log keeps anything from being imported twice.
        let start = match (uv, last) {
            (Some(v), Some(l)) if v == validity => l,
            (Some(_), Some(_)) => 0,
            _ => {
                let top = imap.uids_after(0)?.last().copied().unwrap_or(0);
                lk(&self.desk).intake_set_cursor(validity, top)?;
                imap.logout();
                return Ok(format!("Connected. Starting from now: {} already in the folder {} left alone.", plural(exists as usize, "message", "messages"), if exists == 1 { "is" } else { "are" }));
            }
        };
        let uids = imap.uids_after(start)?;
        let more = uids.len() > INTAKE_BATCH;
        let (mut tickets, mut replies, mut unsorted, mut skipped, mut ratings) = (0, 0, 0, 0, 0);
        let mut cursor = start;
        for uid in uids.into_iter().take(INTAKE_BATCH) {
            let raw = imap.fetch(uid)?;
            let mut d = lk(&self.desk);
            match raw {
                None => {
                    d.intake_skip(&format!("big:{validity}:{uid}"), Some(uid), "Larger than 25 MB: left in the mailbox.", now)?;
                    skipped += 1;
                }
                Some(raw) => {
                    let m = parse_mail(&raw);
                    match d.intake_take(&message_key(&m.message_id, &raw), Some(uid), &m, now)? {
                        IntakeOutcome::Ticket(_) => tickets += 1,
                        IntakeOutcome::Reply(_) => replies += 1,
                        IntakeOutcome::Unsorted(_) => unsorted += 1,
                        IntakeOutcome::Skipped(_) => skipped += 1,
                        IntakeOutcome::Rating(..) => ratings += 1,
                    }
                }
            }
            cursor = uid;
            d.intake_set_cursor(validity, cursor)?;
        }
        if cursor == start {
            lk(&self.desk).intake_set_cursor(validity, start)?;
        }
        imap.logout();
        let mut out = format!(
            "{}, {}, {} to sort, {} skipped",
            plural(tickets, "new ticket", "new tickets"),
            plural(replies, "reply", "replies"),
            unsorted,
            skipped
        );
        if ratings > 0 {
            out.push_str(&format!(", {}", plural(ratings, "rating", "ratings")));
        }
        if more {
            out.push_str("; more waiting for the next check");
        }
        out.push('.');
        Ok(out)
    }
}

// ------------------------------------------------------------ commands

#[derive(Serialize)]
pub(crate) struct IntakeView {
    settings: IntakeSettings,
    password_set: bool,
    status: String,
    failing: bool,
}

pub(crate) fn intake_settings(s: &Ctx) -> R<IntakeView> {
    let t = now();
    let (settings, password_set, st, ..) = s.desk()?.intake_settings()?;
    Ok(IntakeView { settings, password_set, status: st.sentence(&|x| short_local(x, t)), failing: !st.last_error.is_empty() })
}

pub(crate) fn save_intake_settings(s: &Ctx, settings: IntakeSettings, password: Option<String>) -> R<()> {
    s.desk()?.set_intake_settings(&settings, password.as_deref())
}

impl Server {
    pub(crate) fn intake_test_run(&self) -> R<String> {
        let (mut imap, st, ..) = self.intake_open()?;
        let (_, n) = imap.select(&st.folder)?;
        imap.logout();
        Ok(format!("Connected: signed in and \"{}\" holds {}. Nothing was read or changed.", st.folder, plural(n as usize, "message", "messages")))
    }
}

pub(crate) fn intake_test(s: &Ctx) -> R<String> {
    s.srv.integration_run(&super::adapters::Intake, RunKind::Test, now(), s.me()?)
}

pub(crate) fn intake_check_now(s: &Ctx) -> R<String> {
    s.srv.integration_run(&super::adapters::Intake, RunKind::Check, now(), s.me()?)
}

#[derive(Serialize)]
pub(crate) struct UnsortedView {
    id: Id,
    received: String,
    from: String,
    subject: String,
    body: String,
    why: String,
    attachments: i64,
}

pub(crate) fn unsorted_mail(s: &Ctx) -> R<Vec<UnsortedView>> {
    let t = now();
    Ok(s.desk()?
        .unsorted_mail()?
        .into_iter()
        .map(|m: UnsortedMail| UnsortedView {
            id: m.id,
            received: short_local(m.received_at, t),
            from: if m.from_name.is_empty() { m.from_addr } else { format!("{} <{}>", m.from_name, m.from_addr) },
            subject: if m.subject.is_empty() { "(no subject)".into() } else { m.subject },
            body: m.body,
            why: m.why,
            attachments: m.attachments,
        })
        .collect())
}

/// Opens a ticket for the client from an Unsorted email; returns the ticket.
pub(crate) fn assign_mail(s: &Ctx, id: Id, client_id: Id) -> R<Id> {
    let me = s.me()?;
    s.desk()?.assign_unsorted(id, client_id, me, now())
}

pub(crate) fn discard_mail(s: &Ctx, id: Id) -> R<()> {
    let me = s.me()?;
    s.desk()?.discard_unsorted(id, me, now())
}

#[derive(Serialize)]
pub(crate) struct AttachmentView {
    id: Id,
    filename: String,
    size: String,
    from: String,
    received: String,
}

fn size_text(n: i64) -> String {
    match n {
        n if n < 1024 => format!("{n} bytes"),
        n if n < 1024 * 1024 => format!("{} KB", (n + 512) / 1024),
        n => format!("{:.1} MB", n as f64 / 1_048_576.0),
    }
}

pub(crate) fn ticket_attachments(s: &Ctx, ticket_id: Id) -> R<Vec<AttachmentView>> {
    let t = now();
    let d = s.desk()?;
    d.ticket(ticket_id)?;
    Ok(d.ticket_attachments(ticket_id)?
        .into_iter()
        .map(|a| AttachmentView { id: a.id, filename: a.filename, size: size_text(a.size), from: a.from_addr, received: short_local(a.received_at, t) })
        .collect())
}

/// The attachment as a file for this computer's documents folder (Attachments). Only
/// attachments on a ticket; Unsorted ones are not opened before someone sorts the email.
pub(crate) fn save_attachment(s: &Ctx, id: Id) -> R<SavedFile> {
    let (ticket, name, data) = s.desk()?.attachment(id)?;
    let ticket = ticket.ok_or("Sort the email onto a ticket before saving its attachment.")?;
    let reference = {
        let d = s.desk()?;
        d.reference(d.ticket(ticket)?.number)
    };
    Ok(SavedFile { folder: ATTACHMENTS_FOLDER.into(), name: format!("{reference} {name}"), data: base64_of(&data) })
}

pub const ATTACHMENTS_FOLDER: &str = "Attachments";
