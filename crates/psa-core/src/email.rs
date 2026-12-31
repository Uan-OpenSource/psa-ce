//! Outgoing email (#56): the server's SMTP settings, the send log's states, the retry rule and the
//! texts of the invoice, reply and reminder emails. Sending itself is the server's (psa-server).
//!
//! Rules, each tested below:
//! - Settings need a host, a port 1-65535 and a from address; a user name needs a password.
//! - An address is one `local@domain.tld` without spaces (good enough to refuse typos).
//! - A failed send is tried again after 5 minutes, 30 minutes and 2 hours; then it stays failed.

use crate::billing::Cents;
use crate::templates::*;
use crate::{Id, Ts};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum MailSecurity {
    /// Port 587: plain connection upgraded to TLS (the usual).
    #[default]
    StartTls,
    /// Port 465: TLS from the start.
    Tls,
    /// No encryption (a relay on the local network only).
    Plain,
}

impl MailSecurity {
    pub fn key(self) -> &'static str {
        match self {
            MailSecurity::StartTls => "starttls",
            MailSecurity::Tls => "tls",
            MailSecurity::Plain => "plain",
        }
    }
    pub fn from_key(s: &str) -> Option<MailSecurity> {
        [MailSecurity::StartTls, MailSecurity::Tls, MailSecurity::Plain].into_iter().find(|x| x.key() == s)
    }
    pub fn label(self) -> &'static str {
        match self {
            MailSecurity::StartTls => "STARTTLS (port 587)",
            MailSecurity::Tls => "TLS (port 465)",
            MailSecurity::Plain => "None (local relay only)",
        }
    }
}

/// The server's SMTP settings. The password is kept apart and never sent to a desktop.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct MailSettings {
    pub host: String,
    pub port: u16,
    pub security: MailSecurity,
    /// Empty: the server needs no sign-in.
    pub username: String,
    pub from_address: String,
    pub from_name: String,
    /// Empty: replies go to the from address.
    pub reply_to: String,
}

impl MailSettings {
    pub fn configured(&self) -> bool {
        !self.host.trim().is_empty() && !self.from_address.trim().is_empty()
    }
}

/// A plausible address: one @, something before, a dotted domain after, no spaces.
pub fn validate_address(a: &str) -> Result<(), String> {
    let a = a.trim();
    let ok = match a.split_once('@') {
        Some((local, domain)) => {
            !local.is_empty() && !domain.contains('@') && domain.contains('.') && !domain.starts_with('.') && !domain.ends_with('.') && !a.chars().any(|c| c.is_whitespace() || c == ',' || c == ';' || c == '<' || c == '>')
        }
        None => false,
    };
    if a.is_empty() {
        return Err("Enter an email address.".into());
    }
    if !ok {
        return Err(format!("{a} is not an email address."));
    }
    Ok(())
}

pub fn validate_mail_settings(s: &MailSettings, password_set: bool) -> Result<(), String> {
    if s.host.trim().is_empty() {
        return Err("Enter the mail server's name (for example smtp.example.com).".into());
    }
    if s.host.trim().contains(char::is_whitespace) {
        return Err("The mail server's name has no spaces.".into());
    }
    if s.port == 0 {
        return Err("Enter the mail server's port (587 for STARTTLS, 465 for TLS).".into());
    }
    validate_address(&s.from_address).map_err(|e| format!("From address: {e}"))?;
    if !s.reply_to.trim().is_empty() {
        validate_address(&s.reply_to).map_err(|e| format!("Reply-to address: {e}"))?;
    }
    if !s.username.trim().is_empty() && !password_set {
        return Err("Enter the password for the mail server's user name.".into());
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MailKind {
    Invoice,
    Reply,
    Reminder,
    Test,
    /// An SLA escalation to a board's manager (#62; logged as a reminder before layout 36).
    Escalation,
    /// A quote with its PDF (#41).
    Quote,
    /// A satisfaction survey (#42).
    Survey,
    /// A credit note with its PDF (#78).
    CreditNote,
    /// An email an automation sent from a template or as a canned reply (#78).
    Automation,
    /// A reminder that a client's credit on account is about to expire (#83).
    CreditExpiry,
    /// A watcher's digest of a ticket's updates (#79).
    TicketWatch,
}

impl MailKind {
    pub fn key(self) -> &'static str {
        match self {
            MailKind::Invoice => "invoice",
            MailKind::Reply => "reply",
            MailKind::Reminder => "reminder",
            MailKind::Test => "test",
            MailKind::Escalation => "escalation",
            MailKind::Quote => "quote",
            MailKind::Survey => "survey",
            MailKind::CreditNote => "credit_note",
            MailKind::Automation => "automation",
            MailKind::CreditExpiry => "credit_expiry",
            MailKind::TicketWatch => "ticket_watch",
        }
    }
    pub fn from_key(s: &str) -> Option<MailKind> {
        [MailKind::Invoice, MailKind::Reply, MailKind::Reminder, MailKind::Test, MailKind::Escalation, MailKind::Quote, MailKind::Survey, MailKind::CreditNote, MailKind::Automation, MailKind::CreditExpiry, MailKind::TicketWatch].into_iter().find(|x| x.key() == s)
    }
    pub fn label(self) -> &'static str {
        match self {
            MailKind::Invoice => "Invoice",
            MailKind::Reply => "Ticket reply",
            MailKind::Reminder => "Reminder",
            MailKind::Test => "Test",
            MailKind::Escalation => "Escalation",
            MailKind::Quote => "Quote",
            MailKind::Survey => "Survey",
            MailKind::CreditNote => "Credit note",
            MailKind::Automation => "Automation",
            MailKind::CreditExpiry => "Credit expiry",
            MailKind::TicketWatch => "Ticket watch",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MailState {
    /// Waiting for its (next) try.
    Queued,
    Sent,
    /// Tried MAIL_TRIES times; it will not be tried again.
    Failed,
}

impl MailState {
    pub fn key(self) -> &'static str {
        match self {
            MailState::Queued => "queued",
            MailState::Sent => "sent",
            MailState::Failed => "failed",
        }
    }
    pub fn from_key(s: &str) -> Option<MailState> {
        [MailState::Queued, MailState::Sent, MailState::Failed].into_iter().find(|x| x.key() == s)
    }
}

/// One email in the send log.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MailEntry {
    pub id: Id,
    pub kind: MailKind,
    pub to: String,
    pub subject: String,
    pub body: String,
    /// The invoice whose PDF goes with it.
    pub invoice_id: Option<Id>,
    pub ticket_id: Option<Id>,
    /// The quote version whose PDF goes with it (#41).
    #[serde(default)]
    pub quote_version_id: Option<Id>,
    /// The credit note whose PDF goes with it (#78).
    #[serde(default)]
    pub credit_note_id: Option<Id>,
    pub state: MailState,
    pub attempts: i64,
    /// The last failure, as a sentence.
    pub error: String,
    pub next_try_at: Option<Ts>,
    pub created_at: Ts,
    pub sent_at: Option<Ts>,
    pub by: Option<Id>,
}

/// Tries in all before a mail is failed for good.
pub const MAIL_TRIES: i64 = 4;

/// After the n-th failed try (1-based), when to try again; None: give up.
pub fn retry_after(attempts: i64) -> Option<Ts> {
    match attempts {
        1 => Some(5 * 60),
        2 => Some(30 * 60),
        3 => Some(2 * 3600),
        _ => None,
    }
}

/// The invoice email as the default template makes it.
pub fn invoice_mail(company: &str, client: &str, number: &str, total: Cents, due: &str, contact: &str) -> (String, String) {
    let r = compose_invoice(&default_mail(MailTemplateKind::Invoice), company, client, number, total, due, contact, None);
    (r.subject, r.body)
}

/// A reminder for an invoice not paid in full.
pub fn reminder_mail(company: &str, number: &str, balance: Cents, due: &str, overdue: bool) -> (String, String) {
    let r = compose_reminder(&default_mail(MailTemplateKind::Reminder), company, "", number, balance, due, overdue);
    (r.subject, r.body)
}

/// A public reply on a ticket. The reference stays in the subject so answers find the ticket.
pub fn reply_mail(company: &str, reference: &str, title: &str, body: &str, by: &str) -> (String, String) {
    let r = compose_reply(&default_mail(MailTemplateKind::Reply), company, reference, title, body, by);
    (r.subject, r.body)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ok() -> MailSettings {
        MailSettings { host: "smtp.example.com".into(), port: 587, security: MailSecurity::StartTls, username: String::new(), from_address: "billing@example.com".into(), from_name: "Example IT".into(), reply_to: String::new() }
    }

    #[test]
    fn addresses_and_settings_are_checked() {
        for a in ["pat@example.com", "a.b+c@sub.example.com"] {
            assert!(validate_address(a).is_ok(), "{a}");
        }
        for a in ["", "pat", "pat@", "@example.com", "pat@example", "pat@ex ample.com", "a@b@example.com", "pat@example.com, kim@example.com", "pat@.com"] {
            assert!(validate_address(a).is_err(), "{a}");
        }
        assert!(validate_mail_settings(&ok(), false).is_ok());
        assert!(validate_mail_settings(&MailSettings { host: " ".into(), ..ok() }, false).unwrap_err().contains("mail server's name"));
        assert!(validate_mail_settings(&MailSettings { port: 0, ..ok() }, false).unwrap_err().contains("port"));
        assert!(validate_mail_settings(&MailSettings { from_address: "billing".into(), ..ok() }, false).unwrap_err().starts_with("From address"));
        assert!(validate_mail_settings(&MailSettings { reply_to: "x".into(), ..ok() }, false).unwrap_err().starts_with("Reply-to"));
        assert!(validate_mail_settings(&MailSettings { username: "billing".into(), ..ok() }, false).unwrap_err().contains("password"));
        assert!(validate_mail_settings(&MailSettings { username: "billing".into(), ..ok() }, true).is_ok());
        assert!(ok().configured() && !MailSettings::default().configured());
    }

    #[test]
    fn a_failed_mail_is_tried_again_three_times_then_given_up() {
        assert_eq!((1..=MAIL_TRIES).map(retry_after).collect::<Vec<_>>(), vec![Some(300), Some(1800), Some(7200), None]);
    }

    #[test]
    fn the_texts_name_what_they_are_about() {
        let (s, b) = invoice_mail("Example IT", "Acme", "INV-00042", 123_456, "Jan 13, 2027", "Pat Doe");
        assert_eq!(s, "Invoice INV-00042 from Example IT");
        assert!(b.starts_with("Hello Pat Doe,") && b.contains("$1,234.56") && b.contains("due Jan 13, 2027"), "{b}");
        let (s, b) = reminder_mail("Example IT", "INV-00042", 5_000, "Jan 13, 2027", true);
        assert!(s.starts_with("Reminder: invoice INV-00042") && b.contains("was due Jan 13, 2027") && b.contains("$50.00"), "{b}");
        let (s, b) = reply_mail("Example IT", "T-000123", "Printer jam", "  Fixed it.  ", "Robin Tech");
        assert_eq!(s, "[T-000123] Printer jam");
        assert_eq!(b, "Fixed it.\n\nRobin Tech\nExample IT\n");
    }
}
