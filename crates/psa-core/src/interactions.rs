//! Interactions (#38): calls, emails, meetings and notes with a client, and the client's
//! timeline. Rules, each tested here or in the store:
//! - Calls and emails have a direction (inbound or outbound); meetings and notes have none.
//! - A subject is required (up to 200 characters); details up to 10,000.
//! - When it happened: not more than a day ahead of now.
//! - Minutes only for calls and meetings, 0 to 1440.
//! - A contact or ticket given must be the client's (checked in the store). Interactions are
//!   history: never changed or deleted.
//! - The timeline is newest first; at the same moment, interactions come before tickets, then
//!   money, so a call logged with a ticket reads in order.

use crate::{Cents, Id, Ts};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InteractionKind {
    Call,
    Email,
    Meeting,
    Note,
}

impl InteractionKind {
    pub const ALL: [InteractionKind; 4] = [InteractionKind::Call, InteractionKind::Email, InteractionKind::Meeting, InteractionKind::Note];
    pub fn key(self) -> &'static str {
        match self {
            InteractionKind::Call => "call",
            InteractionKind::Email => "email",
            InteractionKind::Meeting => "meeting",
            InteractionKind::Note => "note",
        }
    }
    pub fn from_key(s: &str) -> Option<InteractionKind> {
        InteractionKind::ALL.into_iter().find(|k| k.key() == s)
    }
    pub fn label(self) -> &'static str {
        match self {
            InteractionKind::Call => "Call",
            InteractionKind::Email => "Email",
            InteractionKind::Meeting => "Meeting",
            InteractionKind::Note => "Note",
        }
    }
    /// Calls and emails go one way or the other.
    pub fn has_direction(self) -> bool {
        matches!(self, InteractionKind::Call | InteractionKind::Email)
    }
    /// Calls and meetings take time.
    pub fn has_minutes(self) -> bool {
        matches!(self, InteractionKind::Call | InteractionKind::Meeting)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InteractionDirection {
    Inbound,
    Outbound,
}

impl InteractionDirection {
    pub fn key(self) -> &'static str {
        match self {
            InteractionDirection::Inbound => "inbound",
            InteractionDirection::Outbound => "outbound",
        }
    }
    pub fn from_key(s: &str) -> Option<InteractionDirection> {
        [InteractionDirection::Inbound, InteractionDirection::Outbound].into_iter().find(|k| k.key() == s)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InteractionInput {
    pub client_id: Id,
    pub contact_id: Option<Id>,
    pub ticket_id: Option<Id>,
    pub kind: InteractionKind,
    pub direction: Option<InteractionDirection>,
    pub subject: String,
    pub details: String,
    /// When it happened; None: now.
    pub at: Option<Ts>,
    pub minutes: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Interaction {
    pub id: Id,
    pub client_id: Id,
    pub contact_id: Option<Id>,
    pub contact: Option<String>,
    pub ticket_id: Option<Id>,
    pub reference: Option<String>,
    pub kind: InteractionKind,
    pub direction: Option<InteractionDirection>,
    pub subject: String,
    pub details: String,
    pub at: Ts,
    pub minutes: Option<i64>,
    pub by: Option<String>,
    pub logged_at: Ts,
}

impl Interaction {
    /// "Outbound call, 12 min, with Pat Example".
    pub fn headline(&self) -> String {
        let mut s = match self.direction {
            Some(InteractionDirection::Inbound) => format!("Inbound {}", self.kind.label().to_lowercase()),
            Some(InteractionDirection::Outbound) => format!("Outbound {}", self.kind.label().to_lowercase()),
            None => self.kind.label().to_string(),
        };
        if let Some(m) = self.minutes.filter(|m| *m > 0) {
            s.push_str(&format!(", {m} min"));
        }
        if let Some(c) = &self.contact {
            s.push_str(&format!(", with {c}"));
        }
        s
    }
}

/// Checks an interaction before it is logged.
pub fn validate_interaction(i: &InteractionInput, now: Ts) -> Result<(), String> {
    let subject = i.subject.trim();
    if subject.is_empty() {
        return Err("Give it a subject: what the call, email or meeting was about.".into());
    }
    if subject.chars().count() > 200 {
        return Err("Keep the subject under 200 characters; the rest goes in the details.".into());
    }
    if i.details.chars().count() > 10_000 {
        return Err("Keep the details under 10,000 characters.".into());
    }
    match (i.kind.has_direction(), i.direction) {
        (true, None) => return Err(format!("Say whether the {} came in or went out.", i.kind.label().to_lowercase())),
        (false, Some(_)) => return Err(format!("A {} has no direction.", i.kind.label().to_lowercase())),
        _ => {}
    }
    if let Some(m) = i.minutes {
        if !i.kind.has_minutes() && m != 0 {
            return Err(format!("Minutes are for calls and meetings, not a {}.", i.kind.label().to_lowercase()));
        }
        if !(0..=1440).contains(&m) {
            return Err("Minutes go from 0 to 1440 (a day).".into());
        }
    }
    if let Some(at) = i.at {
        if at > now + 86_400 {
            return Err("That is more than a day ahead. Log what happened, not what is planned.".into());
        }
    }
    Ok(())
}

// ---------------------------------------------------------------- the client's timeline

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClientEventKind {
    Interaction,
    TicketOpened,
    TicketFinished,
    Invoice,
    CreditNote,
    Payment,
}

impl ClientEventKind {
    /// Which filter shows it: "interactions", "tickets" or "money".
    pub fn group(self) -> &'static str {
        match self {
            ClientEventKind::Interaction => "interactions",
            ClientEventKind::TicketOpened | ClientEventKind::TicketFinished => "tickets",
            _ => "money",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ClientEvent {
    pub at: Ts,
    pub kind: ClientEventKind,
    /// The entry's own id (interaction, ticket, invoice, credit note or payment).
    pub id: Id,
    /// "Outbound call, 12 min, with Pat Example"; "T-000123 opened"; "Invoice INV-00042".
    pub title: String,
    /// The subject, the ticket's title, the amount in words.
    pub detail: String,
    pub by: Option<String>,
    pub ticket_id: Option<Id>,
    pub invoice_id: Option<Id>,
    pub amount: Option<Cents>,
}

/// Newest first; at the same moment interactions, then tickets, then money; then by id.
pub fn sort_timeline(v: &mut [ClientEvent]) {
    v.sort_by(|a, b| b.at.cmp(&a.at).then(a.kind.cmp(&b.kind)).then(b.id.cmp(&a.id)));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(kind: InteractionKind, direction: Option<InteractionDirection>) -> InteractionInput {
        InteractionInput { client_id: 1, contact_id: None, ticket_id: None, kind, direction, subject: "Printer quote".into(), details: String::new(), at: None, minutes: None }
    }

    #[test]
    fn calls_and_emails_have_a_direction_meetings_and_notes_do_not() {
        use InteractionDirection::*;
        use InteractionKind::*;
        assert!(validate_interaction(&input(Call, Some(Outbound)), 0).is_ok());
        assert!(validate_interaction(&input(Email, None), 0).unwrap_err().contains("came in or went out"));
        assert!(validate_interaction(&input(Meeting, Some(Inbound)), 0).unwrap_err().contains("no direction"));
        assert!(validate_interaction(&input(Note, None), 0).is_ok());
    }

    #[test]
    fn subject_minutes_and_time_are_checked() {
        use InteractionKind::*;
        let mut i = input(Meeting, None);
        i.subject = "  ".into();
        assert!(validate_interaction(&i, 0).unwrap_err().contains("subject"));
        i.subject = "x".repeat(201);
        assert!(validate_interaction(&i, 0).is_err());
        i.subject = "Quarterly review".into();
        i.minutes = Some(1441);
        assert!(validate_interaction(&i, 0).unwrap_err().contains("1440"));
        i.minutes = Some(45);
        assert!(validate_interaction(&i, 0).is_ok());
        let mut n = input(Note, None);
        n.minutes = Some(10);
        assert!(validate_interaction(&n, 0).unwrap_err().contains("calls and meetings"));
        i.at = Some(2 * 86_400);
        assert!(validate_interaction(&i, 0).unwrap_err().contains("a day ahead"));
        i.at = Some(3_600);
        assert!(validate_interaction(&i, 0).is_ok(), "later today is fine");
    }

    #[test]
    fn a_headline_says_what_it_was() {
        let i = Interaction {
            id: 1,
            client_id: 1,
            contact_id: Some(2),
            contact: Some("Pat Example".into()),
            ticket_id: None,
            reference: None,
            kind: InteractionKind::Call,
            direction: Some(InteractionDirection::Outbound),
            subject: "s".into(),
            details: String::new(),
            at: 0,
            minutes: Some(12),
            by: None,
            logged_at: 0,
        };
        assert_eq!(i.headline(), "Outbound call, 12 min, with Pat Example");
    }

    #[test]
    fn the_timeline_is_newest_first_with_interactions_before_tickets_at_the_same_moment() {
        let e = |at, kind, id| ClientEvent { at, kind, id, title: String::new(), detail: String::new(), by: None, ticket_id: None, invoice_id: None, amount: None };
        let mut v = vec![e(10, ClientEventKind::Payment, 1), e(20, ClientEventKind::TicketOpened, 5), e(20, ClientEventKind::Interaction, 2), e(30, ClientEventKind::Invoice, 3)];
        sort_timeline(&mut v);
        assert_eq!(v.iter().map(|x| (x.at, x.kind)).collect::<Vec<_>>(), vec![(30, ClientEventKind::Invoice), (20, ClientEventKind::Interaction), (20, ClientEventKind::TicketOpened), (10, ClientEventKind::Payment)]);
        assert_eq!(ClientEventKind::CreditNote.group(), "money");
    }
}
