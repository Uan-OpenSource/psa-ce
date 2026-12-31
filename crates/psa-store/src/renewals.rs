//! Contract renewals (#35). Layout 33: `contract_renewals` (a contract's terms; none means the
//! defaults) and `renewal_tickets` (one per contract and renewal date, never changed). Rules in
//! words: `psa_core::renewals`. The server's beat calls `open_renewal_tickets_due`; nothing else
//! opens renewal tickets (recurring invoice runs do not).

use crate::{e, Desk, R};
use psa_core::*;
use rusqlite::{params, OptionalExtension, Transaction};

pub(crate) fn layout33(tx: &Transaction) -> rusqlite::Result<()> {
    tx.execute_batch(
        r#"
CREATE TABLE contract_renewals (
  contract_id INTEGER PRIMARY KEY REFERENCES contracts(id),
  kind TEXT NOT NULL DEFAULT 'ends' CHECK (kind IN ('ends','auto','evergreen')),
  term_months INTEGER NOT NULL DEFAULT 12 CHECK (term_months BETWEEN 1 AND 60),
  notice_days INTEGER NOT NULL DEFAULT 30 CHECK (notice_days BETWEEN 0 AND 365)
);
CREATE TABLE renewal_tickets (
  id INTEGER PRIMARY KEY,
  contract_id INTEGER NOT NULL REFERENCES contracts(id),
  renewal_on TEXT NOT NULL,
  ticket_id INTEGER REFERENCES tickets(id),
  at INTEGER NOT NULL,
  note TEXT NOT NULL DEFAULT '',
  UNIQUE (contract_id, renewal_on)
);
CREATE TRIGGER renewal_tickets_no_update BEFORE UPDATE ON renewal_tickets BEGIN SELECT RAISE(ABORT, 'renewal tickets are history'); END;
CREATE TRIGGER renewal_tickets_no_delete BEFORE DELETE ON renewal_tickets BEGIN SELECT RAISE(ABORT, 'renewal tickets are history'); END;
"#,
    )
}

impl Desk {
    pub fn renewal_terms(&self, contract_id: Id) -> R<RenewalTerms> {
        Ok(self
            .conn
            .query_row("SELECT kind, term_months, notice_days FROM contract_renewals WHERE contract_id=?1", [contract_id], |r| {
                Ok(RenewalTerms { kind: RenewalKind::from_key(&r.get::<_, String>(0)?).unwrap_or(RenewalKind::Ends), term_months: r.get(1)?, notice_days: r.get(2)? })
            })
            .optional()
            .map_err(e)?
            .unwrap_or_default())
    }

    pub fn set_renewal_terms(&mut self, contract_id: Id, t: &RenewalTerms) -> R<()> {
        validate_renewal(t)?;
        self.contract(contract_id)?;
        self.conn
            .execute(
                "INSERT INTO contract_renewals(contract_id, kind, term_months, notice_days) VALUES (?1,?2,?3,?4)
                 ON CONFLICT(contract_id) DO UPDATE SET kind=excluded.kind, term_months=excluded.term_months, notice_days=excluded.notice_days",
                params![contract_id, t.kind.key(), t.term_months, t.notice_days],
            )
            .map_err(e)?;
        Ok(())
    }

    /// The renewal ticket opened for a contract's renewal date, if any: (ticket id, reference).
    fn renewal_ticket(&self, contract_id: Id, on: &str) -> R<Option<(Id, String)>> {
        let t: Option<Option<Id>> = self
            .conn
            .query_row("SELECT ticket_id FROM renewal_tickets WHERE contract_id=?1 AND renewal_on=?2", params![contract_id, on], |r| r.get(0))
            .optional()
            .map_err(e)?;
        match t.flatten() {
            Some(id) => Ok(Some((id, self.reference(self.ticket(id)?.number)))),
            None => Ok(None),
        }
    }

    /// Contracts renewing (or ending, or due a review) within 90 days, soonest first.
    pub fn upcoming_renewals(&self, now: Ts) -> R<Vec<UpcomingRenewal>> {
        let today = self.today(now)?;
        let names: std::collections::HashMap<Id, String> = self.list_clients("")?.into_iter().map(|c| (c.id, c.name)).collect();
        let mut out = vec![];
        for c in self.contracts(None)? {
            let t = self.renewal_terms(c.id)?;
            let Some(on) = next_renewal(&c, &t, today) else { continue };
            let days = (on - today).num_days();
            if days > RENEWAL_WINDOW_DAYS {
                continue;
            }
            let by = notice_by(on, t.notice_days);
            let ticket = self.renewal_ticket(c.id, &date_text(on))?;
            out.push(UpcomingRenewal {
                contract_id: c.id,
                client_id: c.client_id,
                client: names.get(&c.client_id).cloned().unwrap_or_default(),
                contract: c.name.clone(),
                kind: t.kind,
                renewal_on: date_text(on),
                notice_by: date_text(by),
                days_left: days,
                notice_passed: by < today,
                ticket_id: ticket.as_ref().map(|x| x.0),
                ticket: ticket.map(|x| x.1),
            });
        }
        out.sort_by(|a, b| a.renewal_on.cmp(&b.renewal_on).then(a.client.cmp(&b.client)).then(a.contract_id.cmp(&b.contract_id)));
        Ok(out)
    }

    /// Opens the renewal tickets due today (30 days before each renewal date, up to the date),
    /// once per contract and date. Returns the new tickets.
    pub fn open_renewal_tickets_due(&mut self, now: Ts) -> R<Vec<Id>> {
        let today = self.today(now)?;
        let mut opened = vec![];
        for c in self.contracts(None)? {
            let t = self.renewal_terms(c.id)?;
            let Some(on) = next_renewal(&c, &t, today) else { continue };
            if !renewal_ticket_due(on, today) {
                continue;
            }
            let done: bool = self
                .conn
                .query_row("SELECT EXISTS (SELECT 1 FROM renewal_tickets WHERE contract_id=?1 AND renewal_on=?2)", params![c.id, date_text(on)], |r| r.get(0))
                .map_err(e)?;
            if done {
                continue;
            }
            let by = notice_by(on, t.notice_days);
            let what = renewal_word(t.kind);
            let nt = NewTicket {
                client_id: c.client_id,
                contact_id: None,
                title: format!("Contract renewal: {}, {what} {}", c.name, fmt_date_short(on)),
                priority_id: None,
                assign: Assign::default(),
                description: format!("{} {what} on {}. {} Notice by {}.", c.name, fmt_date_short(on), renewal_sentence(&c, &t, today), fmt_date_short(by)),
                board_id: None,
                category_id: None,
            };
            let (ticket, note) = match self.create_ticket(&nt, None, now) {
                Ok(id) => {
                    opened.push(id);
                    (Some(id), format!("Opened {}.", self.reference(self.ticket(id)?.number)))
                }
                Err(why) => (None, format!("Not opened: {why}")),
            };
            self.conn
                .execute("INSERT INTO renewal_tickets(contract_id, renewal_on, ticket_id, at, note) VALUES (?1,?2,?3,?4,?5)", params![c.id, date_text(on), ticket, now, note])
                .map_err(e)?;
        }
        Ok(opened)
    }
}
