//! Outgoing email's settings and send log (#56). Layout 21. The log is the outbox too: a queued
//! row is due at `next_try_at`; the server's schedule sends it and records the result. Rows are
//! never deleted; only their state moves (queued to sent, or queued to failed after the last try).

use crate::{e, Desk, R};
use psa_core::*;
use rusqlite::{params, OptionalExtension, Row, Transaction};

pub(crate) fn layout21(tx: &Transaction) -> rusqlite::Result<()> {
    tx.execute_batch(
        r#"
CREATE TABLE mail_settings (
  id INTEGER PRIMARY KEY CHECK (id = 1),
  host TEXT NOT NULL DEFAULT '',
  port INTEGER NOT NULL DEFAULT 587,
  security TEXT NOT NULL DEFAULT 'starttls' CHECK (security IN ('starttls','tls','plain')),
  username TEXT NOT NULL DEFAULT '',
  password TEXT NOT NULL DEFAULT '',
  from_address TEXT NOT NULL DEFAULT '',
  from_name TEXT NOT NULL DEFAULT '',
  reply_to TEXT NOT NULL DEFAULT ''
);
INSERT INTO mail_settings(id) VALUES (1);
CREATE TABLE mail_log (
  id INTEGER PRIMARY KEY,
  kind TEXT NOT NULL CHECK (kind IN ('invoice','reply','reminder','test')),
  to_address TEXT NOT NULL,
  subject TEXT NOT NULL,
  body TEXT NOT NULL,
  invoice_id INTEGER REFERENCES invoices(id),
  ticket_id INTEGER REFERENCES tickets(id),
  state TEXT NOT NULL DEFAULT 'queued' CHECK (state IN ('queued','sent','failed')),
  attempts INTEGER NOT NULL DEFAULT 0,
  error TEXT NOT NULL DEFAULT '',
  next_try_at INTEGER,
  created_at INTEGER NOT NULL,
  sent_at INTEGER,
  by_id INTEGER REFERENCES techs(id)
);
CREATE INDEX mail_log_due ON mail_log(state, next_try_at);
CREATE TRIGGER mail_log_no_delete BEFORE DELETE ON mail_log BEGIN SELECT RAISE(ABORT, 'the send log is history'); END;
-- What was sent stays as it was sent.
CREATE TRIGGER mail_log_sent_fixed BEFORE UPDATE ON mail_log WHEN OLD.state = 'sent'
BEGIN SELECT RAISE(ABORT, 'a sent email cannot change'); END;
CREATE TRIGGER mail_log_text_fixed BEFORE UPDATE OF to_address, subject, body, kind, invoice_id, ticket_id ON mail_log
BEGIN SELECT RAISE(ABORT, 'an email in the log keeps its text'); END;
"#,
    )
}

const MAIL_COLS: &str = "id, kind, to_address, subject, body, invoice_id, ticket_id, state, attempts, error, next_try_at, created_at, sent_at, by_id, quote_version_id, credit_note_id";

fn mail_from_row(r: &Row) -> rusqlite::Result<MailEntry> {
    Ok(MailEntry {
        id: r.get(0)?,
        kind: MailKind::from_key(&r.get::<_, String>(1)?).unwrap_or(MailKind::Test),
        to: r.get(2)?,
        subject: r.get(3)?,
        body: r.get(4)?,
        invoice_id: r.get(5)?,
        ticket_id: r.get(6)?,
        state: MailState::from_key(&r.get::<_, String>(7)?).unwrap_or(MailState::Failed),
        attempts: r.get(8)?,
        error: r.get(9)?,
        next_try_at: r.get(10)?,
        created_at: r.get(11)?,
        sent_at: r.get(12)?,
        by: r.get(13)?,
        quote_version_id: r.get(14)?,
        credit_note_id: r.get(15)?,
    })
}

/// What a new email says and goes with.
#[derive(Debug, Clone, Default)]
pub struct NewMail {
    pub kind: Option<MailKind>,
    pub to: String,
    pub subject: String,
    pub body: String,
    pub invoice_id: Option<Id>,
    pub ticket_id: Option<Id>,
    /// A quote version whose PDF goes with it (#41).
    pub quote_version_id: Option<Id>,
    /// A credit note whose PDF goes with it (#78).
    pub credit_note_id: Option<Id>,
}

impl Desk {
    /// The settings and whether a password is kept (the password itself stays here).
    pub fn mail_settings(&self) -> R<(MailSettings, bool)> {
        self.conn
            .query_row("SELECT host, port, security, username, from_address, from_name, reply_to, password <> '' FROM mail_settings WHERE id=1", [], |r| {
                Ok((
                    MailSettings {
                        host: r.get(0)?,
                        port: r.get::<_, i64>(1)?.clamp(0, 65_535) as u16,
                        security: MailSecurity::from_key(&r.get::<_, String>(2)?).unwrap_or_default(),
                        username: r.get(3)?,
                        from_address: r.get(4)?,
                        from_name: r.get(5)?,
                        reply_to: r.get(6)?,
                    },
                    r.get(7)?,
                ))
            })
            .map_err(e)
    }

    /// For the server's sending only.
    pub fn mail_password(&self) -> R<String> {
        self.conn.query_row("SELECT password FROM mail_settings WHERE id=1", [], |r| r.get(0)).map_err(e)
    }

    /// Saves the settings. `password`: None keeps the one kept, Some("") clears it.
    pub fn set_mail_settings(&mut self, s: &MailSettings, password: Option<&str>) -> R<()> {
        let (_, had) = self.mail_settings()?;
        let will_have = match password {
            Some(p) => !p.is_empty(),
            None => had,
        };
        validate_mail_settings(s, will_have)?;
        self.conn
            .execute(
                "UPDATE mail_settings SET host=?1, port=?2, security=?3, username=?4, from_address=?5, from_name=?6, reply_to=?7, password=COALESCE(?8, password) WHERE id=1",
                params![s.host.trim(), s.port, s.security.key(), s.username.trim(), s.from_address.trim(), s.from_name.trim(), s.reply_to.trim(), password],
            )
            .map_err(e)?;
        Ok(())
    }

    /// Puts an email in the log, due now.
    pub fn queue_mail(&mut self, m: &NewMail, by: Option<Id>, now: Ts) -> R<Id> {
        validate_address(&m.to)?;
        let (settings, _) = self.mail_settings()?;
        if !settings.configured() {
            return Err("Email is not set up yet. An administrator sets the mail server in Settings > Email.".into());
        }
        self.conn
            .execute(
                "INSERT INTO mail_log(kind, to_address, subject, body, invoice_id, ticket_id, next_try_at, created_at, by_id, quote_version_id, credit_note_id) VALUES (?1,?2,?3,?4,?5,?6,?7,?7,?8,?9,?10)",
                params![m.kind.unwrap_or(MailKind::Test).key(), m.to.trim(), m.subject, m.body, m.invoice_id, m.ticket_id, now, by, m.quote_version_id, m.credit_note_id],
            )
            .map_err(e)?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn mail(&self, id: Id) -> R<MailEntry> {
        self.conn
            .query_row(&format!("SELECT {MAIL_COLS} FROM mail_log WHERE id=?1"), [id], mail_from_row)
            .optional()
            .map_err(e)?
            .ok_or_else(|| "That email is not in the log.".into())
    }

    /// Queued emails whose time has come, oldest first.
    pub fn due_mail(&self, now: Ts) -> R<Vec<MailEntry>> {
        let mut st = self.conn.prepare(&format!("SELECT {MAIL_COLS} FROM mail_log WHERE state='queued' AND next_try_at <= ?1 ORDER BY next_try_at, id")).map_err(e)?;
        let rows = st.query_map([now], mail_from_row).map_err(e)?.collect::<Result<Vec<_>, _>>().map_err(e)?;
        Ok(rows)
    }

    /// The send log, newest first.
    pub fn mail_log(&self, limit: i64) -> R<Vec<MailEntry>> {
        let mut st = self.conn.prepare(&format!("SELECT {MAIL_COLS} FROM mail_log ORDER BY created_at DESC, id DESC LIMIT ?1")).map_err(e)?;
        let rows = st.query_map([limit.clamp(1, 1000)], mail_from_row).map_err(e)?.collect::<Result<Vec<_>, _>>().map_err(e)?;
        Ok(rows)
    }

    pub fn mail_sent(&mut self, id: Id, now: Ts) -> R<()> {
        self.conn.execute("UPDATE mail_log SET state='sent', attempts=attempts+1, sent_at=?2, next_try_at=NULL, error='' WHERE id=?1 AND state='queued'", params![id, now]).map_err(e)?;
        Ok(())
    }

    /// Records a failed try: queued again for later, or failed for good after the last try.
    pub fn mail_failed(&mut self, id: Id, error: &str, now: Ts) -> R<MailEntry> {
        let m = self.mail(id)?;
        if m.state != MailState::Queued {
            return Ok(m);
        }
        let attempts = m.attempts + 1;
        let (state, next) = match retry_after(attempts) {
            Some(after) => (MailState::Queued, Some(now + after)),
            None => (MailState::Failed, None),
        };
        self.conn
            .execute("UPDATE mail_log SET state=?2, attempts=?3, error=?4, next_try_at=?5 WHERE id=?1", params![id, state.key(), attempts, error, next])
            .map_err(e)?;
        self.mail(id)
    }
}
