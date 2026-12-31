//! Email intake (#23). Layout 43: the intake mailbox's settings (the password stays in this file
//! on the server) and where the last check stopped (UIDVALIDITY and the last UID seen), the
//! processed-message log (one row per message, keyed by its Message-ID or a hash, so nothing is
//! imported twice; the rows from unknown senders are the Unsorted list), and the attachments,
//! kept with their message and its ticket. Rules: `psa_core::intake`.

use crate::{e, Desk, R};
use psa_core::*;
use rusqlite::{params, OptionalExtension, Transaction};

pub(crate) fn layout43(tx: &Transaction) -> rusqlite::Result<()> {
    tx.execute_batch(
        r#"
CREATE TABLE intake_settings (
  id INTEGER PRIMARY KEY CHECK (id = 1),
  enabled INTEGER NOT NULL DEFAULT 0,
  host TEXT NOT NULL DEFAULT '',
  port INTEGER NOT NULL DEFAULT 993,
  security TEXT NOT NULL DEFAULT 'tls' CHECK (security IN ('tls','plain')),
  username TEXT NOT NULL DEFAULT '',
  password TEXT NOT NULL DEFAULT '',
  folder TEXT NOT NULL DEFAULT 'INBOX',
  poll_minutes INTEGER NOT NULL DEFAULT 2 CHECK (poll_minutes BETWEEN 1 AND 60),
  uidvalidity INTEGER,
  last_uid INTEGER,
  last_try_at INTEGER,
  last_success_at INTEGER,
  last_error TEXT NOT NULL DEFAULT '',
  last_summary TEXT NOT NULL DEFAULT ''
);
INSERT INTO intake_settings(id) VALUES (1);
CREATE TABLE intake_messages (
  id INTEGER PRIMARY KEY,
  message_key TEXT NOT NULL UNIQUE,
  uid INTEGER,
  received_at INTEGER NOT NULL,
  from_addr TEXT NOT NULL DEFAULT '',
  from_name TEXT NOT NULL DEFAULT '',
  subject TEXT NOT NULL DEFAULT '',
  body TEXT NOT NULL DEFAULT '',
  remote_images INTEGER NOT NULL DEFAULT 0,
  outcome TEXT NOT NULL CHECK (outcome IN ('ticket','reply','unsorted','assigned','discarded','skipped')),
  why TEXT NOT NULL DEFAULT '',
  ticket_id INTEGER REFERENCES tickets(id),
  handled_by INTEGER REFERENCES techs(id),
  handled_at INTEGER
);
CREATE INDEX intake_messages_outcome ON intake_messages(outcome);
CREATE TABLE intake_attachments (
  id INTEGER PRIMARY KEY,
  message_id INTEGER NOT NULL REFERENCES intake_messages(id),
  ticket_id INTEGER REFERENCES tickets(id),
  filename TEXT NOT NULL,
  content_type TEXT NOT NULL DEFAULT '',
  size INTEGER NOT NULL,
  data BLOB NOT NULL
);
CREATE INDEX intake_attachments_ticket ON intake_attachments(ticket_id);
CREATE INDEX intake_attachments_message ON intake_attachments(message_id);
"#,
    )
}

/// What happened to one message.
#[derive(Debug, Clone, PartialEq)]
pub enum IntakeOutcome {
    /// A new ticket for a known contact's client.
    Ticket(Id),
    /// Added to its ticket as the client's reply.
    Reply(Id),
    /// From nobody known (or not safely matched): waits in the Unsorted list.
    Unsorted(Id),
    /// Seen before, an automatic reply, or empty: nothing done (logged once).
    Skipped(String),
    /// A satisfaction rating for the ticket (#42); false when it was not recorded.
    Rating(Id, bool),
}

/// One Unsorted message, for the list.
#[derive(Debug, Clone, PartialEq)]
pub struct UnsortedMail {
    pub id: Id,
    pub received_at: Ts,
    pub from_addr: String,
    pub from_name: String,
    pub subject: String,
    pub body: String,
    pub why: String,
    pub attachments: i64,
}

/// One attachment as a list shows it.
#[derive(Debug, Clone, PartialEq)]
pub struct AttachmentRow {
    pub id: Id,
    pub filename: String,
    pub content_type: String,
    pub size: i64,
    pub received_at: Ts,
    pub from_addr: String,
}

fn status_of(r: &rusqlite::Row) -> rusqlite::Result<IntegrationStatus> {
    Ok(IntegrationStatus { last_try_at: r.get("last_try_at")?, last_success_at: r.get("last_success_at")?, last_error: r.get("last_error")?, last_summary: r.get("last_summary")? })
}

impl Desk {
    /// (settings, password kept, status, uidvalidity, last uid).
    pub fn intake_settings(&self) -> R<(IntakeSettings, bool, IntegrationStatus, Option<i64>, Option<i64>)> {
        self.conn
            .query_row("SELECT * FROM intake_settings WHERE id=1", [], |r| {
                Ok((
                    IntakeSettings {
                        enabled: r.get("enabled")?,
                        host: r.get("host")?,
                        port: r.get("port")?,
                        security: ImapSecurity::from_key(&r.get::<_, String>("security")?),
                        username: r.get("username")?,
                        folder: r.get("folder")?,
                        poll_minutes: r.get("poll_minutes")?,
                    },
                    !r.get::<_, String>("password")?.is_empty(),
                    status_of(r)?,
                    r.get("uidvalidity")?,
                    r.get("last_uid")?,
                ))
            })
            .map_err(e)
    }

    /// For the server's own use only.
    pub fn intake_password(&self) -> R<String> {
        self.conn.query_row("SELECT password FROM intake_settings WHERE id=1", [], |r| r.get(0)).map_err(e)
    }

    /// `password`: None keeps the one kept, Some("") clears it. Another mailbox starts afresh
    /// (from the mail that arrives after the next check).
    pub fn set_intake_settings(&mut self, s: &IntakeSettings, password: Option<&str>) -> R<()> {
        let s = validate_intake_settings(s)?;
        let pw = match password {
            Some(p) => p.to_string(),
            None => self.intake_password()?,
        };
        if pw.contains(['\r', '\n']) || pw.len() > 512 {
            return Err("The password cannot hold line breaks.".into());
        }
        if s.enabled && pw.is_empty() {
            return Err("Give the mailbox's password (or app password) before turning email intake on.".into());
        }
        let (old, ..) = self.intake_settings()?;
        self.conn
            .execute(
                "UPDATE intake_settings SET enabled=?1, host=?2, port=?3, security=?4, username=?5, password=?6, folder=?7, poll_minutes=?8 WHERE id=1",
                params![s.enabled, s.host, s.port, s.security.key(), s.username, pw, s.folder, s.poll_minutes],
            )
            .map_err(e)?;
        if old.host != s.host || old.username != s.username || old.folder != s.folder || old.port != s.port {
            self.conn.execute("UPDATE intake_settings SET uidvalidity=NULL, last_uid=NULL, last_try_at=NULL, last_error='', last_summary='' WHERE id=1", []).map_err(e)?;
        } else if password.is_some() {
            self.conn.execute("UPDATE intake_settings SET last_try_at=NULL, last_error='' WHERE id=1", []).map_err(e)?;
        }
        Ok(())
    }

    pub fn intake_record_try(&mut self, outcome: &Result<String, String>, now: Ts) -> R<()> {
        match outcome {
            Ok(summary) => self.conn.execute("UPDATE intake_settings SET last_try_at=?1, last_success_at=?1, last_error='', last_summary=?2 WHERE id=1", params![now, summary]),
            Err(why) => self.conn.execute("UPDATE intake_settings SET last_try_at=?1, last_error=?2 WHERE id=1", params![now, why]),
        }
        .map_err(e)?;
        Ok(())
    }

    /// Where the mailbox has been read to.
    pub fn intake_set_cursor(&mut self, uidvalidity: i64, last_uid: i64) -> R<()> {
        self.conn.execute("UPDATE intake_settings SET uidvalidity=?1, last_uid=?2 WHERE id=1", params![uidvalidity, last_uid]).map_err(e)?;
        Ok(())
    }

    pub fn intake_seen(&self, key: &str) -> R<bool> {
        self.conn.query_row("SELECT EXISTS (SELECT 1 FROM intake_messages WHERE message_key=?1)", [key], |r| r.get(0)).map_err(e)
    }

    /// The one client whose contact has this address (None when nobody has it, or contacts of
    /// two clients share it): (client, contact).
    fn contact_by_address(&self, addr: &str) -> R<Option<(Id, Id)>> {
        if addr.is_empty() {
            return Ok(None);
        }
        let mut st = self.conn.prepare("SELECT client_id, id FROM contacts WHERE lower(trim(email))=?1 ORDER BY id").map_err(e)?;
        let rows: Vec<(Id, Id)> = st.query_map([addr], |r| Ok((r.get(0)?, r.get(1)?))).map_err(e)?.collect::<Result<_, _>>().map_err(e)?;
        let mut clients: Vec<Id> = rows.iter().map(|r| r.0).collect();
        clients.dedup();
        Ok(if clients.len() == 1 { rows.first().copied() } else { None })
    }

    fn log_message(&mut self, key: &str, uid: Option<i64>, m: &ParsedMail, body: &str, outcome: &str, why: &str, ticket: Option<Id>, now: Ts) -> R<Id> {
        self.conn
            .execute(
                "INSERT INTO intake_messages(message_key, uid, received_at, from_addr, from_name, subject, body, remote_images, outcome, why, ticket_id) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11)",
                params![key, uid, now, m.from_addr, m.from_name, m.subject, body, m.remote_images as i64, outcome, why, ticket],
            )
            .map_err(e)?;
        let id = self.conn.last_insert_rowid();
        for a in &m.attachments {
            self.conn
                .execute(
                    "INSERT INTO intake_attachments(message_id, ticket_id, filename, content_type, size, data) VALUES (?1,?2,?3,?4,?5,?6)",
                    params![id, ticket, a.filename, a.content_type, a.data.len() as i64, a.data],
                )
                .map_err(e)?;
        }
        Ok(id)
    }

    /// The body a ticket or note gets: the text, a line for remote images not loaded and for
    /// attachments kept.
    fn intake_body(m: &ParsedMail, text: &str) -> String {
        let mut b = if text.trim().is_empty() { "(The email had no text.)".to_string() } else { text.to_string() };
        if m.remote_images > 0 {
            b.push_str(&format!("\n\n({} remote image{} in the email {} not loaded.)", m.remote_images, if m.remote_images == 1 { "" } else { "s" }, if m.remote_images == 1 { "was" } else { "were" }));
        }
        if !m.attachments.is_empty() {
            let names: Vec<&str> = m.attachments.iter().map(|a| a.filename.as_str()).collect();
            b.push_str(&format!("\n\nAttached: {}.", names.join(", ")));
        }
        cap_text(&b)
    }

    fn new_ticket_from(&mut self, m: &ParsedMail, client: Id, contact: Option<Id>, by: Option<Id>, now: Ts) -> R<Id> {
        let title: String = if m.subject.trim().is_empty() { "(no subject)".to_string() } else { m.subject.chars().take(TITLE_MAX).collect() };
        let from = if m.from_name.is_empty() { m.from_addr.clone() } else { format!("{} <{}>", m.from_name, m.from_addr) };
        let desc = Self::intake_body(m, &format!("Email from {from}:\n\n{}", m.text));
        let nt = NewTicket { client_id: client, contact_id: contact, title, priority_id: None, assign: Assign::BoardDefault, description: desc, board_id: None, category_id: None };
        self.create_ticket(&nt, by, now)
    }

    /// Takes one message from the mailbox, once. A reply (a ticket reference in the subject) from
    /// a contact of that ticket's client goes onto the ticket as the client's reply; other mail
    /// from a known contact opens a ticket for their client; anything else waits in Unsorted.
    pub fn intake_take(&mut self, raw_key: &str, uid: Option<i64>, m: &ParsedMail, now: Ts) -> R<IntakeOutcome> {
        if self.intake_seen(raw_key)? {
            return Ok(IntakeOutcome::Skipped("Imported before.".into()));
        }
        if m.auto_reply {
            let why = "An automatic reply (out of office or a bounce): not made into a ticket.";
            self.log_message(raw_key, uid, &ParsedMail { attachments: vec![], ..m.clone() }, "", "skipped", why, None, now)?;
            return Ok(IntakeOutcome::Skipped(why.into()));
        }
        let known = self.contact_by_address(&m.from_addr)?;
        let prefix = self.numbering().prefix.clone();
        // A satisfaction rating (#42): recorded on the ticket's survey, never a note or a ticket.
        if let Some((rating, n)) = parse_rating_subject(&m.subject, &prefix) {
            let t: Option<Id> = self.conn.query_row("SELECT id FROM tickets WHERE number=?1", [n], |r| r.get(0)).optional().map_err(e)?;
            if let Some(t) = t {
                let client = self.ticket(t)?.client_id;
                if known.is_some_and(|k| k.0 == client) {
                    let comment = survey_comment(&m.text);
                    let recorded = self.record_survey_answer(t, rating, &comment, now)?;
                    let why = if recorded { format!("A rating of {rating} out of 5, recorded on the ticket.") } else { format!("A rating of {rating} out of 5, but the ticket's survey is already answered or was never sent: ignored.") };
                    self.log_message(raw_key, uid, m, &comment, "rating", &why, Some(t), now)?;
                    return Ok(IntakeOutcome::Rating(t, recorded));
                }
            }
        }
        if let Some(n) = find_reference(&m.subject, &prefix) {
            let t: Option<Id> = self.conn.query_row("SELECT id FROM tickets WHERE number=?1", [n], |r| r.get(0)).optional().map_err(e)?;
            if let Some(t) = t {
                let client = self.ticket(t)?.client_id;
                if known.is_some_and(|k| k.0 == client) {
                    let body = Self::intake_body(m, &strip_quoted(&m.text));
                    self.add_client_reply(t, &body, now)?;
                    self.log_message(raw_key, uid, m, &body, "reply", "", Some(t), now)?;
                    return Ok(IntakeOutcome::Reply(t));
                }
                let r = self.reference(n);
                let why = format!("Refers to {r}, but the sender is not a contact of that ticket's client.");
                let id = self.log_message(raw_key, uid, m, &Self::intake_body(m, &m.text), "unsorted", &why, None, now)?;
                return Ok(IntakeOutcome::Unsorted(id));
            }
        }
        match known {
            Some((client, contact)) => {
                let t = self.new_ticket_from(m, client, Some(contact), None, now)?;
                self.log_message(raw_key, uid, m, "", "ticket", "", Some(t), now)?;
                Ok(IntakeOutcome::Ticket(t))
            }
            None => {
                let why = if m.from_addr.is_empty() {
                    "The sender's address could not be read.".to_string()
                } else if self.conn.query_row("SELECT COUNT(DISTINCT client_id) FROM contacts WHERE lower(trim(email))=?1", [&m.from_addr], |r| r.get::<_, i64>(0)).map_err(e)? > 1 {
                    format!("{} is a contact of more than one client.", m.from_addr)
                } else {
                    format!("{} is not a contact of any client.", m.from_addr)
                };
                let id = self.log_message(raw_key, uid, m, &Self::intake_body(m, &m.text), "unsorted", &why, None, now)?;
                Ok(IntakeOutcome::Unsorted(id))
            }
        }
    }

    /// A message too big to take: logged so it is not tried again, left in the mailbox.
    pub fn intake_skip(&mut self, key: &str, uid: Option<i64>, why: &str, now: Ts) -> R<()> {
        if !self.intake_seen(key)? {
            self.log_message(key, uid, &ParsedMail::default(), "", "skipped", why, None, now)?;
        }
        Ok(())
    }

    pub fn unsorted_mail(&self) -> R<Vec<UnsortedMail>> {
        let mut st = self
            .conn
            .prepare(
                "SELECT m.id, m.received_at, m.from_addr, m.from_name, m.subject, m.body, m.why, (SELECT COUNT(*) FROM intake_attachments a WHERE a.message_id=m.id)
                 FROM intake_messages m WHERE m.outcome='unsorted' ORDER BY m.received_at, m.id",
            )
            .map_err(e)?;
        let v = st
            .query_map([], |r| Ok(UnsortedMail { id: r.get(0)?, received_at: r.get(1)?, from_addr: r.get(2)?, from_name: r.get(3)?, subject: r.get(4)?, body: r.get(5)?, why: r.get(6)?, attachments: r.get(7)? }))
            .map_err(e)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(e)?;
        Ok(v)
    }

    pub fn unsorted_count(&self) -> R<i64> {
        self.conn.query_row("SELECT COUNT(*) FROM intake_messages WHERE outcome='unsorted'", [], |r| r.get(0)).map_err(e)
    }

    fn unsorted_row(&self, id: Id) -> R<(String, String, String, String, i64)> {
        self.conn
            .query_row("SELECT from_addr, from_name, subject, body, remote_images FROM intake_messages WHERE id=?1 AND outcome='unsorted'", [id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)))
            .optional()
            .map_err(e)?
            .ok_or_else(|| "That email is no longer in Unsorted (someone else may have dealt with it).".to_string())
    }

    /// Opens a ticket for `client` from an Unsorted email (the sender becomes the ticket's contact
    /// when they are one of that client's contacts). Its attachments go with it.
    pub fn assign_unsorted(&mut self, id: Id, client: Id, by: Option<Id>, now: Ts) -> R<Id> {
        let (from_addr, from_name, subject, body, _) = self.unsorted_row(id)?;
        self.client(client)?;
        let contact: Option<Id> = self.conn.query_row("SELECT id FROM contacts WHERE client_id=?1 AND lower(trim(email))=?2 ORDER BY id LIMIT 1", params![client, from_addr], |r| r.get(0)).optional().map_err(e)?;
        let title: String = if subject.trim().is_empty() { "(no subject)".into() } else { subject.chars().take(TITLE_MAX).collect() };
        let from = if from_name.is_empty() { from_addr.clone() } else { format!("{from_name} <{from_addr}>") };
        let nt = NewTicket { client_id: client, contact_id: contact, title, priority_id: None, assign: Assign::BoardDefault, description: cap_text(&format!("Email from {from}:\n\n{body}")), board_id: None, category_id: None };
        let t = self.create_ticket(&nt, by, now)?;
        self.conn.execute("UPDATE intake_messages SET outcome='assigned', ticket_id=?2, handled_by=?3, handled_at=?4 WHERE id=?1", params![id, t, by, now]).map_err(e)?;
        self.conn.execute("UPDATE intake_attachments SET ticket_id=?2 WHERE message_id=?1", params![id, t]).map_err(e)?;
        Ok(t)
    }

    /// Drops an Unsorted email (spam, nothing to do). It stays in the log so it is not imported
    /// again; its attachments are deleted.
    pub fn discard_unsorted(&mut self, id: Id, by: Option<Id>, now: Ts) -> R<()> {
        self.unsorted_row(id)?;
        self.conn.execute("UPDATE intake_messages SET outcome='discarded', body='', handled_by=?2, handled_at=?3 WHERE id=?1", params![id, by, now]).map_err(e)?;
        self.conn.execute("DELETE FROM intake_attachments WHERE message_id=?1", [id]).map_err(e)?;
        Ok(())
    }

    pub fn ticket_attachments(&self, ticket: Id) -> R<Vec<AttachmentRow>> {
        let mut st = self
            .conn
            .prepare("SELECT a.id, a.filename, a.content_type, a.size, m.received_at, m.from_addr FROM intake_attachments a JOIN intake_messages m ON m.id=a.message_id WHERE a.ticket_id=?1 ORDER BY m.received_at, a.id")
            .map_err(e)?;
        let v = st
            .query_map([ticket], |r| Ok(AttachmentRow { id: r.get(0)?, filename: r.get(1)?, content_type: r.get(2)?, size: r.get(3)?, received_at: r.get(4)?, from_addr: r.get(5)? }))
            .map_err(e)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(e)?;
        Ok(v)
    }

    /// (ticket it belongs to, or None while Unsorted; file name; bytes).
    pub fn attachment(&self, id: Id) -> R<(Option<Id>, String, Vec<u8>)> {
        self.conn
            .query_row("SELECT ticket_id, filename, data FROM intake_attachments WHERE id=?1", [id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .optional()
            .map_err(e)?
            .ok_or_else(|| "That attachment is no longer kept.".into())
    }
}
