//! Interactions (#38) and the client's timeline. Layout 39: `interactions`, never changed or
//! deleted. The timeline merges the client's interactions, tickets opened and finished, and
//! (when asked) invoices, credit notes and payments, newest first. Rules: `psa_core::interactions`.

use crate::{e, Desk, R};
use psa_core::*;
use rusqlite::{params, OptionalExtension, Transaction};

pub(crate) fn layout39(tx: &Transaction) -> rusqlite::Result<()> {
    tx.execute_batch(
        r#"
CREATE TABLE interactions (
  id INTEGER PRIMARY KEY,
  client_id INTEGER NOT NULL REFERENCES clients(id),
  contact_id INTEGER REFERENCES contacts(id),
  ticket_id INTEGER REFERENCES tickets(id),
  kind TEXT NOT NULL CHECK (kind IN ('call','email','meeting','note')),
  direction TEXT CHECK (direction IS NULL OR direction IN ('inbound','outbound')),
  subject TEXT NOT NULL CHECK (length(trim(subject)) > 0),
  details TEXT NOT NULL DEFAULT '',
  at INTEGER NOT NULL,
  minutes INTEGER CHECK (minutes IS NULL OR minutes BETWEEN 0 AND 1440),
  by_id INTEGER REFERENCES techs(id),
  logged_at INTEGER NOT NULL
);
CREATE INDEX interactions_client ON interactions(client_id, at);
CREATE INDEX interactions_ticket ON interactions(ticket_id);
CREATE TRIGGER interactions_no_update BEFORE UPDATE ON interactions BEGIN SELECT RAISE(ABORT, 'interactions are history; log another to put one right'); END;
CREATE TRIGGER interactions_no_delete BEFORE DELETE ON interactions BEGIN SELECT RAISE(ABORT, 'interactions are history; log another to put one right'); END;
"#,
    )
}

/// Which parts of the timeline the asker may see.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TimelineParts {
    pub tickets: bool,
    pub invoices: bool,
    pub payments: bool,
}

const INTERACTION_SQL: &str = "SELECT i.id, i.client_id, i.contact_id, k.name, i.ticket_id, t.number, i.kind, i.direction, i.subject, i.details, i.at, i.minutes, u.name, i.logged_at
     FROM interactions i LEFT JOIN contacts k ON k.id = i.contact_id LEFT JOIN tickets t ON t.id = i.ticket_id LEFT JOIN techs u ON u.id = i.by_id";

impl Desk {
    /// Logs an interaction (checked by the core; the contact and ticket must be the client's).
    pub fn log_interaction(&mut self, i: &InteractionInput, by: Option<Id>, now: Ts) -> R<Id> {
        validate_interaction(i, now)?;
        self.client(i.client_id)?;
        if let Some(c) = i.contact_id {
            let ok: bool = self.conn.query_row("SELECT EXISTS (SELECT 1 FROM contacts WHERE id=?1 AND client_id=?2)", params![c, i.client_id], |r| r.get(0)).map_err(e)?;
            if !ok {
                return Err("That contact is not one of this client's. Choose one of theirs, or nobody.".into());
            }
        }
        if let Some(t) = i.ticket_id {
            let ok: bool = self.conn.query_row("SELECT EXISTS (SELECT 1 FROM tickets WHERE id=?1 AND client_id=?2)", params![t, i.client_id], |r| r.get(0)).map_err(e)?;
            if !ok {
                return Err("That ticket is another client's. Choose one of this client's tickets, or none.".into());
            }
        }
        self.conn
            .execute(
                "INSERT INTO interactions(client_id, contact_id, ticket_id, kind, direction, subject, details, at, minutes, by_id, logged_at) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11)",
                params![
                    i.client_id,
                    i.contact_id,
                    i.ticket_id,
                    i.kind.key(),
                    i.direction.map(|d| d.key()),
                    i.subject.trim(),
                    i.details.trim(),
                    i.at.unwrap_or(now),
                    if i.kind.has_minutes() { i.minutes } else { None },
                    by,
                    now
                ],
            )
            .map_err(e)?;
        Ok(self.conn.last_insert_rowid())
    }

    fn interactions_where(&self, cond: &str, id: Id, before: Ts, limit: i64) -> R<Vec<Interaction>> {
        let sql = format!("{INTERACTION_SQL} WHERE {cond} AND i.at < ?2 ORDER BY i.at DESC, i.id DESC LIMIT ?3");
        let mut st = self.conn.prepare(&sql).map_err(e)?;
        let rows = st
            .query_map(params![id, before, limit], |r| {
                Ok((
                    (r.get::<_, Id>(0)?, r.get::<_, Id>(1)?, r.get::<_, Option<Id>>(2)?, r.get::<_, Option<String>>(3)?, r.get::<_, Option<Id>>(4)?, r.get::<_, Option<i64>>(5)?),
                    (r.get::<_, String>(6)?, r.get::<_, Option<String>>(7)?, r.get::<_, String>(8)?, r.get::<_, String>(9)?, r.get::<_, Ts>(10)?, r.get::<_, Option<i64>>(11)?, r.get::<_, Option<String>>(12)?, r.get::<_, Ts>(13)?),
                ))
            })
            .map_err(e)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(e)?;
        Ok(rows
            .into_iter()
            .map(|((id, client_id, contact_id, contact, ticket_id, number), (kind, direction, subject, details, at, minutes, by, logged_at))| Interaction {
                id,
                client_id,
                contact_id,
                contact,
                ticket_id,
                reference: number.map(|n| self.reference(n)),
                kind: InteractionKind::from_key(&kind).unwrap_or(InteractionKind::Note),
                direction: direction.and_then(|d| InteractionDirection::from_key(&d)),
                subject,
                details,
                at,
                minutes,
                by,
                logged_at,
            })
            .collect())
    }

    /// A client's interactions, newest first.
    pub fn client_interactions(&self, client: Id) -> R<Vec<Interaction>> {
        self.interactions_where("i.client_id = ?1", client, i64::MAX, i64::MAX)
    }

    /// A ticket's interactions, newest first.
    pub fn ticket_interactions(&self, ticket: Id) -> R<Vec<Interaction>> {
        self.interactions_where("i.ticket_id = ?1", ticket, i64::MAX, i64::MAX)
    }

    /// The client's timeline before `before` (exclusive), newest first, at most `limit` entries,
    /// with the parts asked for. Also says whether there is more.
    pub fn client_timeline(&self, client: Id, parts: TimelineParts, before: Option<Ts>, limit: i64) -> R<(Vec<ClientEvent>, bool)> {
        self.client(client)?;
        let before = before.unwrap_or(i64::MAX);
        let take = limit + 1;
        let mut v: Vec<ClientEvent> = self
            .interactions_where("i.client_id = ?1", client, before, take)?
            .into_iter()
            .map(|i| ClientEvent {
                at: i.at,
                kind: ClientEventKind::Interaction,
                id: i.id,
                title: i.headline(),
                detail: match &i.reference {
                    Some(r) => format!("{} ({r})", i.subject),
                    None => i.subject.clone(),
                },
                by: i.by.clone(),
                ticket_id: i.ticket_id,
                invoice_id: None,
                amount: None,
            })
            .collect();
        let zone = self.billing_zone()?;
        let mut push = |sql: &str, f: &dyn Fn(&rusqlite::Row) -> rusqlite::Result<ClientEvent>| -> R<()> {
            let mut st = self.conn.prepare(sql).map_err(e)?;
            let rows = st.query_map(params![client, before, take], |r| f(r)).map_err(e)?.collect::<Result<Vec<_>, _>>().map_err(e)?;
            v.extend(rows);
            Ok(())
        };
        if parts.tickets {
            push(
                "SELECT t.id, t.number, t.title, t.created_at FROM tickets t WHERE t.client_id = ?1 AND t.created_at < ?2 ORDER BY t.created_at DESC, t.id DESC LIMIT ?3",
                &|r| {
                    Ok(ClientEvent { at: r.get(3)?, kind: ClientEventKind::TicketOpened, id: r.get(0)?, title: format!("{} opened", self.reference(r.get(1)?)), detail: r.get(2)?, by: None, ticket_id: Some(r.get(0)?), invoice_id: None, amount: None })
                },
            )?;
            push(
                "SELECT t.id, t.number, t.title, s.at, s.to_status, u.name FROM status_changes s JOIN tickets t ON t.id = s.ticket_id LEFT JOIN techs u ON u.id = s.by_id
                 WHERE t.client_id = ?1 AND s.to_status IN ('resolved','closed') AND s.at < ?2 ORDER BY s.at DESC, s.id DESC LIMIT ?3",
                &|r| {
                    let to: String = r.get(4)?;
                    Ok(ClientEvent {
                        at: r.get(3)?,
                        kind: ClientEventKind::TicketFinished,
                        id: r.get(0)?,
                        title: format!("{} {}", self.reference(r.get(1)?), if to == "closed" { "closed" } else { "resolved" }),
                        detail: r.get(2)?,
                        by: r.get(5)?,
                        ticket_id: Some(r.get(0)?),
                        invoice_id: None,
                        amount: None,
                    })
                },
            )?;
        }
        if parts.invoices {
            push(
                "SELECT i.id, i.number, i.finalized_at, (SELECT COALESCE(SUM(amount + tax), 0) FROM invoice_lines l WHERE l.invoice_id = i.id), u.name
                 FROM invoices i LEFT JOIN techs u ON u.id = i.finalized_by WHERE i.client_id = ?1 AND i.state = 'finalized' AND COALESCE(i.finalized_at, 0) < ?2 ORDER BY i.finalized_at DESC, i.id DESC LIMIT ?3",
                &|r| {
                    let amount: Cents = r.get(3)?;
                    Ok(ClientEvent { at: r.get::<_, Option<Ts>>(2)?.unwrap_or(0), kind: ClientEventKind::Invoice, id: r.get(0)?, title: format!("Invoice {}", r.get::<_, String>(1)?), detail: format!("{} finalized", fmt_money(amount)), by: r.get(4)?, ticket_id: None, invoice_id: Some(r.get(0)?), amount: Some(amount) })
                },
            )?;
            let cn: Vec<(Id, String, Id, String, Cents, String)> = {
                let mut st = self
                    .conn
                    .prepare("SELECT n.id, n.number, n.invoice_id, n.issued_on, n.amount, n.reason FROM credit_notes n WHERE n.client_id = ?1 ORDER BY n.issued_on DESC, n.id DESC")
                    .map_err(e)?;
                let x = st.query_map([client], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?))).map_err(e)?.collect::<Result<Vec<_>, _>>().map_err(e)?;
                x
            };
            for (id, number, inv, on, amount, reason) in cn {
                let at = parse_date(&on).map(|d| day_start(&zone, d)).unwrap_or(0);
                if at < before {
                    v.push(ClientEvent { at, kind: ClientEventKind::CreditNote, id, title: format!("Credit note {number}"), detail: format!("{}: {reason}", fmt_money(amount)), by: None, ticket_id: None, invoice_id: Some(inv), amount: Some(amount) });
                }
            }
        }
        if parts.payments {
            let pays: Vec<(Id, String, Cents, String, String)> = {
                let mut st = self.conn.prepare("SELECT p.id, p.received_on, p.amount, p.method, p.reference FROM payments p WHERE p.client_id = ?1 ORDER BY p.received_on DESC, p.id DESC").map_err(e)?;
                let x = st.query_map([client], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))).map_err(e)?.collect::<Result<Vec<_>, _>>().map_err(e)?;
                x
            };
            for (id, on, amount, method, reference) in pays {
                let at = parse_date(&on).map(|d| day_start(&zone, d)).unwrap_or(0);
                if at < before {
                    let how = PaymentMethod::from_key(&method).map(|m| m.label()).unwrap_or("Payment");
                    v.push(ClientEvent {
                        at,
                        kind: ClientEventKind::Payment,
                        id,
                        title: format!("Payment received, {}", fmt_money(amount)),
                        detail: if reference.is_empty() { how.to_string() } else { format!("{how} {reference}") },
                        by: None,
                        ticket_id: None,
                        invoice_id: None,
                        amount: Some(amount),
                    });
                }
            }
        }
        sort_timeline(&mut v);
        let more = v.len() as i64 > limit;
        v.truncate(limit.max(0) as usize);
        Ok((v, more))
    }

    /// One interaction (tests and the server's answers).
    pub fn interaction(&self, id: Id) -> R<Interaction> {
        self.interactions_where("i.id = ?1", id, i64::MAX, 1)?.into_iter().next().ok_or_else(|| "That interaction does not exist.".to_string())
    }

    /// The contact on a ticket, for Log interaction on the ticket page.
    pub fn ticket_contact(&self, ticket: Id) -> R<Option<Id>> {
        Ok(self.conn.query_row("SELECT contact_id FROM tickets WHERE id=?1", [ticket], |r| r.get(0)).optional().map_err(e)?.flatten())
    }
}
