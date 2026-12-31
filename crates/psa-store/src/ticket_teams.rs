//! Teams and watchers (#79), the storage. Layout 64.
//!
//! - `teams`, `team_members`, `tickets.team_id`: a ticket has an optional team; when it also has an
//!   assignee, the assignee is in the team (a trigger keeps that true whatever path sets either).
//!   A retired team takes no new tickets; a person cannot leave a team while they hold its tickets
//!   that are not closed.
//! - `ticket_watchers` (who follows what), `ticket_watch_log` (every add and remove, append-only),
//!   `watch_cursor` (what the beat has already looked at) and `watch_mail_log` (what each digest
//!   did, or why it was not sent).

use crate::NewMail;
use crate::{e, Desk, R};
use psa_core::*;
use rusqlite::{params, OptionalExtension, Transaction};
use std::collections::BTreeMap;

pub(crate) fn layout64(tx: &Transaction) -> rusqlite::Result<()> {
    tx.execute_batch(
        r#"
CREATE TABLE teams (
  id INTEGER PRIMARY KEY,
  name TEXT NOT NULL COLLATE NOCASE UNIQUE CHECK (length(trim(name)) > 0),
  retired INTEGER NOT NULL DEFAULT 0 CHECK (retired IN (0,1))
);
CREATE TABLE team_members (
  team_id INTEGER NOT NULL REFERENCES teams(id),
  tech_id INTEGER NOT NULL REFERENCES techs(id),
  PRIMARY KEY (team_id, tech_id)
);
ALTER TABLE tickets ADD COLUMN team_id INTEGER REFERENCES teams(id);
CREATE INDEX tickets_team ON tickets(team_id) WHERE team_id IS NOT NULL;
CREATE TRIGGER tickets_assignee_in_team_update BEFORE UPDATE OF assignee_id, team_id ON tickets
WHEN NEW.team_id IS NOT NULL AND NEW.assignee_id IS NOT NULL
 AND NOT EXISTS (SELECT 1 FROM team_members WHERE team_id = NEW.team_id AND tech_id = NEW.assignee_id)
BEGIN SELECT RAISE(ABORT, 'ASSIGNEE_NOT_IN_TEAM'); END;
CREATE TRIGGER tickets_assignee_in_team_insert BEFORE INSERT ON tickets
WHEN NEW.team_id IS NOT NULL AND NEW.assignee_id IS NOT NULL
 AND NOT EXISTS (SELECT 1 FROM team_members WHERE team_id = NEW.team_id AND tech_id = NEW.assignee_id)
BEGIN SELECT RAISE(ABORT, 'ASSIGNEE_NOT_IN_TEAM'); END;
CREATE TRIGGER tickets_team_not_retired BEFORE UPDATE OF team_id ON tickets
WHEN NEW.team_id IS NOT NULL AND NEW.team_id IS NOT OLD.team_id AND (SELECT retired FROM teams WHERE id = NEW.team_id) = 1
BEGIN SELECT RAISE(ABORT, 'TEAM_RETIRED'); END;
CREATE TRIGGER tickets_team_not_on_merged BEFORE UPDATE OF team_id ON tickets
WHEN OLD.merged_into IS NOT NULL AND NEW.team_id IS NOT OLD.team_id
BEGIN SELECT RAISE(ABORT, 'TICKET_MERGED'); END;
CREATE TRIGGER team_members_not_holding BEFORE DELETE ON team_members
WHEN EXISTS (SELECT 1 FROM tickets t JOIN ticket_statuses s ON s.id = t.status_id
             WHERE t.team_id = OLD.team_id AND t.assignee_id = OLD.tech_id AND s.kind <> 'closed')
BEGIN SELECT RAISE(ABORT, 'MEMBER_HOLDS_TICKETS'); END;

CREATE TABLE ticket_watchers (
  ticket_id INTEGER NOT NULL REFERENCES tickets(id),
  tech_id INTEGER NOT NULL REFERENCES techs(id),
  by_id INTEGER REFERENCES techs(id),
  at INTEGER NOT NULL,
  PRIMARY KEY (ticket_id, tech_id)
);
CREATE INDEX ticket_watchers_tech ON ticket_watchers(tech_id);
CREATE TRIGGER ticket_watchers_not_on_merged BEFORE INSERT ON ticket_watchers
WHEN (SELECT merged_into FROM tickets WHERE id = NEW.ticket_id) IS NOT NULL
BEGIN SELECT RAISE(ABORT, 'TICKET_MERGED'); END;
CREATE TABLE ticket_watch_log (
  id INTEGER PRIMARY KEY,
  ticket_id INTEGER NOT NULL REFERENCES tickets(id),
  tech_id INTEGER NOT NULL REFERENCES techs(id),
  added INTEGER NOT NULL CHECK (added IN (0,1)),
  by_id INTEGER REFERENCES techs(id),
  at INTEGER NOT NULL
);
CREATE TRIGGER ticket_watch_log_no_update BEFORE UPDATE ON ticket_watch_log BEGIN SELECT RAISE(ABORT, 'the watch log is history'); END;
CREATE TRIGGER ticket_watch_log_no_delete BEFORE DELETE ON ticket_watch_log BEGIN SELECT RAISE(ABORT, 'the watch log is history'); END;
-- The beat's place: updates older than this were looked at already. The first beat after the
-- upgrade starts from what is there now, so old tickets produce no mail.
CREATE TABLE watch_cursor (
  id INTEGER PRIMARY KEY CHECK (id = 1),
  note_id INTEGER NOT NULL,
  change_id INTEGER NOT NULL
);
INSERT INTO watch_cursor(id, note_id, change_id) VALUES (1, (SELECT COALESCE(MAX(id), 0) FROM notes), (SELECT COALESCE(MAX(id), 0) FROM status_changes));
CREATE TABLE watch_mail_log (
  id INTEGER PRIMARY KEY,
  ticket_id INTEGER NOT NULL REFERENCES tickets(id),
  tech_id INTEGER NOT NULL REFERENCES techs(id),
  at INTEGER NOT NULL,
  updates INTEGER NOT NULL,
  mail_id INTEGER REFERENCES mail_log(id),
  note TEXT NOT NULL DEFAULT ''
);
CREATE TRIGGER watch_mail_log_no_update BEFORE UPDATE ON watch_mail_log BEGIN SELECT RAISE(ABORT, 'the watch log is history'); END;
CREATE TRIGGER watch_mail_log_no_delete BEFORE DELETE ON watch_mail_log BEGIN SELECT RAISE(ABORT, 'the watch log is history'); END;
"#,
    )?;
    crate::escalations::rewrite_table_check(tx, "mail_log", MAIL_KIND_CHECK_62, MAIL_KIND_CHECK_64)?;
    // Managers run the teams; everyone who edits tickets can watch.
    crate::charges::grant_perms(tx, &[(2, Permission::Do(Action::ManageTeams))])
}

const MAIL_KIND_CHECK_62: &str = "kind TEXT NOT NULL CHECK (kind IN ('invoice','reply','reminder','test','escalation','quote','survey','credit_note','automation','credit_expiry'))";
const MAIL_KIND_CHECK_64: &str = "kind TEXT NOT NULL CHECK (kind IN ('invoice','reply','reminder','test','escalation','quote','survey','credit_note','automation','credit_expiry','ticket_watch'))";

/// A digest attempt, for the log views and tests.
#[derive(Debug, Clone, PartialEq)]
pub struct WatchMailRow {
    pub ticket_id: Id,
    pub tech_id: Id,
    pub updates: i64,
    pub mail_id: Option<Id>,
    pub note: String,
}

impl Desk {
    // ---------------------------------------------------------------- teams

    /// Every team with its members and how many of its tickets are not closed; active first.
    pub fn teams(&self) -> R<Vec<Team>> {
        let mut st = self
            .conn
            .prepare(
                "SELECT t.id, t.name, t.retired,
                   (SELECT COUNT(*) FROM tickets k JOIN ticket_statuses s ON s.id = k.status_id WHERE k.team_id = t.id AND s.kind <> 'closed')
                 FROM teams t ORDER BY t.retired, t.name COLLATE NOCASE",
            )
            .map_err(e)?;
        let rows = st
            .query_map([], |r| Ok((r.get::<_, Id>(0)?, r.get::<_, String>(1)?, r.get::<_, bool>(2)?, r.get::<_, i64>(3)?)))
            .map_err(e)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(e)?;
        drop(st);
        let mut out = Vec::new();
        for (id, name, retired, open_tickets) in rows {
            let mut m = self.conn.prepare("SELECT tech_id FROM team_members WHERE team_id=?1 ORDER BY tech_id").map_err(e)?;
            let members = m.query_map([id], |r| r.get::<_, Id>(0)).map_err(e)?.collect::<Result<Vec<_>, _>>().map_err(e)?;
            out.push(Team { id, name, retired, members, open_tickets });
        }
        Ok(out)
    }

    fn team(&self, id: Id) -> R<Team> {
        self.teams()?.into_iter().find(|t| t.id == id).ok_or_else(|| "That team does not exist.".to_string())
    }

    pub fn add_team(&mut self, name: &str) -> R<Id> {
        let others: Vec<String> = self.teams()?.into_iter().map(|t| t.name).collect();
        let name = validate_team_name(name, &others)?;
        self.conn.execute("INSERT INTO teams(name) VALUES (?1)", [&name]).map_err(e)?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn rename_team(&mut self, id: Id, name: &str) -> R<()> {
        let team = self.team(id)?;
        let others: Vec<String> = self.teams()?.into_iter().filter(|t| t.id != id).map(|t| t.name).collect();
        let name = validate_team_name(name, &others)?;
        let _ = team;
        self.conn.execute("UPDATE teams SET name=?2 WHERE id=?1", params![id, name]).map_err(e)?;
        Ok(())
    }

    pub fn set_team_retired(&mut self, id: Id, retired: bool) -> R<()> {
        self.team(id)?;
        self.conn.execute("UPDATE teams SET retired=?2 WHERE id=?1", params![id, retired]).map_err(e)?;
        Ok(())
    }

    /// Replaces the team's members. A person who holds its tickets that are not closed cannot be
    /// taken out; only active people can be added.
    pub fn set_team_members(&mut self, id: Id, members: &[Id]) -> R<()> {
        let team = self.team(id)?;
        let mut want: Vec<Id> = members.to_vec();
        want.sort();
        want.dedup();
        let active = self.techs()?;
        for m in &want {
            if !team.members.contains(m) && !active.iter().any(|t| t.id == *m) {
                return Err("That person does not exist or is switched off.".into());
            }
        }
        for gone in team.members.iter().filter(|m| !want.contains(m)) {
            let holds: i64 = self
                .conn
                .query_row("SELECT COUNT(*) FROM tickets t JOIN ticket_statuses s ON s.id = t.status_id WHERE t.team_id=?1 AND t.assignee_id=?2 AND s.kind <> 'closed'", params![id, gone], |r| r.get(0))
                .map_err(e)?;
            let who = self.tech_name(Some(*gone)).unwrap_or_else(|| "Someone".into());
            if let Some(why) = team_leave_refusal(&who, &team.name, holds) {
                return Err(why);
            }
        }
        let tx = self.conn.transaction().map_err(e)?;
        for gone in team.members.iter().filter(|m| !want.contains(m)) {
            tx.execute("DELETE FROM team_members WHERE team_id=?1 AND tech_id=?2", params![id, gone]).map_err(e)?;
        }
        for add in want.iter().filter(|m| !team.members.contains(m)) {
            tx.execute("INSERT INTO team_members(team_id, tech_id) VALUES (?1,?2)", params![id, add]).map_err(e)?;
        }
        tx.commit().map_err(e)?;
        Ok(())
    }

    /// The teams a person is in (retired ones too: their tickets are still theirs).
    pub fn teams_of(&self, tech: Id) -> R<Vec<Id>> {
        let mut st = self.conn.prepare("SELECT team_id FROM team_members WHERE tech_id=?1 ORDER BY team_id").map_err(e)?;
        let v = st.query_map([tech], |r| r.get::<_, Id>(0)).map_err(e)?.collect::<Result<Vec<_>, _>>().map_err(e)?;
        Ok(v)
    }

    /// The ticket's team.
    pub fn ticket_team(&self, ticket: Id) -> R<Option<NamedRef>> {
        self.conn
            .query_row("SELECT m.id, m.name FROM tickets t JOIN teams m ON m.id = t.team_id WHERE t.id=?1", [ticket], |r| Ok(NamedRef { id: r.get(0)?, name: r.get(1)? }))
            .optional()
            .map_err(e)
    }

    /// Puts the ticket in a team, or takes it out (None). Its assignee must be in the team.
    pub fn set_ticket_team(&mut self, ticket: Id, team: Option<Id>, now: Ts) -> R<()> {
        self.set_ticket_team_by(ticket, team, None, now)
    }

    /// As `set_ticket_team`; the history (#93) records `by` as who did it.
    pub fn set_ticket_team_by(&mut self, ticket: Id, team: Option<Id>, by: Option<Id>, now: Ts) -> R<()> {
        let t = self.ticket(ticket)?;
        let current = self.ticket_team(ticket)?.map(|x| x.id);
        if current == team {
            return Ok(());
        }
        if let Some(id) = team {
            let tm = self.team(id)?;
            if tm.retired {
                return Err(format!("The team {} is retired and takes no new tickets.", tm.name));
            }
            if let Some(a) = t.assignee_id {
                let who = self.tech_name(Some(a)).unwrap_or_else(|| "The assignee".into());
                if let Some(why) = team_assign_refusal(&who, &tm.name, tm.members.contains(&a)) {
                    return Err(why);
                }
            }
        }
        self.as_actor(by, |d| d.conn.execute("UPDATE tickets SET team_id=?2, updated_at=?3 WHERE id=?1", params![ticket, team, now]).map_err(e))?;
        self.auto_emit(Trigger::TicketUpdated, ticket, None, now);
        Ok(())
    }

    /// The refusal for assigning `assignee` a ticket, from its team (None: allowed).
    pub(crate) fn assignee_team_refusal(&self, ticket: Id, assignee: Option<Id>) -> R<Option<String>> {
        let (Some(a), Some(team)) = (assignee, self.ticket_team(ticket)?) else { return Ok(None) };
        let member = self.team(team.id)?.members.contains(&a);
        let who = self.tech_name(Some(a)).unwrap_or_else(|| "That person".into());
        Ok(team_assign_refusal(&who, &team.name, member))
    }

    // ---------------------------------------------------------------- watchers

    /// The people watching a ticket, in the order they started.
    pub fn watchers(&self, ticket: Id) -> R<Vec<Watcher>> {
        let mut st = self
            .conn
            .prepare(
                "SELECT w.tech_id, a.name, COALESCE(b.name, ''), w.at FROM ticket_watchers w
                 JOIN techs a ON a.id = w.tech_id LEFT JOIN techs b ON b.id = w.by_id
                 WHERE w.ticket_id=?1 ORDER BY w.at, w.tech_id",
            )
            .map_err(e)?;
        let v = st
            .query_map([ticket], |r| Ok(Watcher { tech_id: r.get(0)?, name: r.get(1)?, added_by: r.get(2)?, at: r.get(3)? }))
            .map_err(e)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(e)?;
        Ok(v)
    }

    /// Starts `tech` watching the ticket. Returns false when they already were.
    pub fn watch_ticket(&mut self, ticket: Id, tech: Id, by: Option<Id>, now: Ts) -> R<bool> {
        self.ticket(ticket)?;
        if !self.techs()?.iter().any(|t| t.id == tech) {
            return Err("That person does not exist or is switched off.".into());
        }
        let tx = self.conn.transaction().map_err(e)?;
        let n = tx.execute("INSERT OR IGNORE INTO ticket_watchers(ticket_id, tech_id, by_id, at) VALUES (?1,?2,?3,?4)", params![ticket, tech, by, now]).map_err(e)?;
        if n == 1 {
            tx.execute("INSERT INTO ticket_watch_log(ticket_id, tech_id, added, by_id, at) VALUES (?1,?2,1,?3,?4)", params![ticket, tech, by, now]).map_err(e)?;
        }
        tx.commit().map_err(e)?;
        Ok(n == 1)
    }

    /// Stops `tech` watching the ticket. Returns false when they were not.
    pub fn unwatch_ticket(&mut self, ticket: Id, tech: Id, by: Option<Id>, now: Ts) -> R<bool> {
        self.ticket(ticket)?;
        let tx = self.conn.transaction().map_err(e)?;
        let n = tx.execute("DELETE FROM ticket_watchers WHERE ticket_id=?1 AND tech_id=?2", params![ticket, tech]).map_err(e)?;
        if n == 1 {
            tx.execute("INSERT INTO ticket_watch_log(ticket_id, tech_id, added, by_id, at) VALUES (?1,?2,0,?3,?4)", params![ticket, tech, by, now]).map_err(e)?;
        }
        tx.commit().map_err(e)?;
        Ok(n == 1)
    }

    /// What the digests did, oldest first.
    pub fn watch_mail_rows(&self) -> R<Vec<WatchMailRow>> {
        let mut st = self.conn.prepare("SELECT ticket_id, tech_id, updates, mail_id, note FROM watch_mail_log ORDER BY id").map_err(e)?;
        let v = st
            .query_map([], |r| Ok(WatchMailRow { ticket_id: r.get(0)?, tech_id: r.get(1)?, updates: r.get(2)?, mail_id: r.get(3)?, note: r.get(4)? }))
            .map_err(e)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(e)?;
        Ok(v)
    }

    /// The beat's watcher work: what was added since the last run (notes of every kind, client
    /// replies, status changes), one email per ticket per watcher, never to the person who made
    /// the update. The place is saved first, so nothing is sent twice; a watcher with no address,
    /// or a mail server that is not set up, is recorded and skipped. Returns the emails queued.
    pub fn run_watch_mail(&mut self, now: Ts) -> R<usize> {
        let (note_cur, change_cur): (i64, i64) = self.conn.query_row("SELECT note_id, change_id FROM watch_cursor WHERE id=1", [], |r| Ok((r.get(0)?, r.get(1)?))).map_err(e)?;
        let max_note: i64 = self.conn.query_row("SELECT COALESCE(MAX(id), 0) FROM notes", [], |r| r.get(0)).map_err(e)?;
        let max_change: i64 = self.conn.query_row("SELECT COALESCE(MAX(id), 0) FROM status_changes", [], |r| r.get(0)).map_err(e)?;
        let assign_cur: i64 = self.conn.query_row("SELECT assign_id FROM watch_cursor WHERE id=1", [], |r| r.get(0)).map_err(e)?;
        let max_assign: i64 = self.conn.query_row("SELECT COALESCE(MAX(id), 0) FROM ticket_assignment_log", [], |r| r.get(0)).map_err(e)?;
        if max_note <= note_cur && max_change <= change_cur && max_assign <= assign_cur {
            return Ok(0);
        }
        // What is new, by ticket, in the order it happened.
        let mut by_ticket: BTreeMap<Id, Vec<(Ts, i64, WatchUpdate)>> = BTreeMap::new();
        {
            let mut st = self
                .conn
                .prepare(
                    "SELECT n.id, n.ticket_id, n.author_id, a.name, n.body, n.internal, n.at FROM notes n LEFT JOIN techs a ON a.id = n.author_id
                     WHERE n.id > ?1 AND n.id <= ?2 ORDER BY n.id",
                )
                .map_err(e)?;
            let rows = st
                .query_map(params![note_cur, max_note], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, Id>(1)?, r.get::<_, Option<Id>>(2)?, r.get::<_, Option<String>>(3)?, r.get::<_, String>(4)?, r.get::<_, bool>(5)?, r.get::<_, Ts>(6)?)))
                .map_err(e)?
                .collect::<Result<Vec<_>, _>>()
                .map_err(e)?;
            for (id, ticket, by, name, body, internal, at) in rows {
                let who = name.unwrap_or_else(|| "The client or an automation".into());
                let what = if internal { "added an internal note" } else { "wrote a public update" };
                by_ticket.entry(ticket).or_default().push((at, id, WatchUpdate { by, text: format!("{who} {what}: {}", watch_excerpt(&body)) }));
            }
            let mut st = self
                .conn
                .prepare(
                    "SELECT c.id, c.ticket_id, c.by_id, a.name, c.at, COALESCE((SELECT name FROM ticket_statuses WHERE id = c.from_status_id), c.from_status),
                            COALESCE((SELECT name FROM ticket_statuses WHERE id = c.to_status_id), c.to_status)
                     FROM status_changes c LEFT JOIN techs a ON a.id = c.by_id WHERE c.id > ?1 AND c.id <= ?2 ORDER BY c.id",
                )
                .map_err(e)?;
            let rows = st
                .query_map(params![change_cur, max_change], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, Id>(1)?, r.get::<_, Option<Id>>(2)?, r.get::<_, Option<String>>(3)?, r.get::<_, Ts>(4)?, r.get::<_, String>(5)?, r.get::<_, String>(6)?)))
                .map_err(e)?
                .collect::<Result<Vec<_>, _>>()
                .map_err(e)?;
            for (id, ticket, by, name, at, from, to) in rows {
                let who = name.unwrap_or_else(|| "An automation".into());
                by_ticket.entry(ticket).or_default().push((at, 1_000_000_000 + id, WatchUpdate { by, text: format!("{who} moved it from {from} to {to}") }));
            }
        }
        // Assignee and team changes (#93), in the same digest.
        {
            let mut st = self
                .conn
                .prepare(
                    "SELECT l.id, l.ticket_id, l.by_id, a.name, l.at, l.field, l.from_name, l.to_name FROM ticket_assignment_log l LEFT JOIN techs a ON a.id = l.by_id
                     WHERE l.id > ?1 AND l.id <= ?2 AND l.starting = 0 ORDER BY l.id",
                )
                .map_err(e)?;
            let rows = st
                .query_map(params![assign_cur, max_assign], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, Id>(1)?, r.get::<_, Option<Id>>(2)?, r.get::<_, Option<String>>(3)?, r.get::<_, Ts>(4)?, r.get::<_, String>(5)?, r.get::<_, Option<String>>(6)?, r.get::<_, Option<String>>(7)?)))
                .map_err(e)?
                .collect::<Result<Vec<_>, _>>()
                .map_err(e)?;
            for (id, ticket, by, name, at, field, from, to) in rows {
                let who = name.unwrap_or_else(|| "An automation".into());
                let what = assignment_text(AssignField::from_key(&field).unwrap_or(AssignField::Assignee), from.as_deref(), to.as_deref(), false);
                by_ticket.entry(ticket).or_default().push((at, 2_000_000_000 + id, WatchUpdate { by, text: format!("{who}: {what}") }));
            }
        }
        self.conn.execute("UPDATE watch_cursor SET note_id=?1, change_id=?2, assign_id=?3 WHERE id=1", params![max_note, max_change, max_assign]).map_err(e)?;
        let configured = self.mail_settings()?.0.configured();
        let company = self.company()?.name;
        let mut queued = 0;
        for (ticket, mut updates) in by_ticket {
            updates.sort_by_key(|(at, order, _)| (*at, *order));
            let watchers = self.watchers(ticket)?;
            if watchers.is_empty() {
                continue;
            }
            let t = self.ticket(ticket)?;
            let (reference, client) = (self.numbering.format(t.number), self.client(t.client_id)?.name);
            for w in watchers {
                // Only what happened since this person started watching, and never their own updates.
                let mine: Vec<WatchUpdate> = updates.iter().filter(|(at, _, u)| *at >= w.at && u.by != Some(w.tech_id)).map(|(_, _, u)| u.clone()).collect();
                if mine.is_empty() {
                    continue;
                }
                let (to, active): (String, bool) = self.conn.query_row("SELECT email, active FROM techs WHERE id=?1", [w.tech_id], |r| Ok((r.get(0)?, r.get(1)?))).map_err(e)?;
                let (mail_id, note) = if !active {
                    (None, format!("Not sent: {}'s account is switched off.", w.name))
                } else if validate_address(&to).is_err() {
                    (None, format!("Not sent: {} has no email address (Settings > Users).", w.name))
                } else if !configured {
                    (None, "Not sent: email is not set up.".to_string())
                } else {
                    let tpl = self.mail_template(MailTemplateKind::TicketWatch)?;
                    let m = compose_ticket_watch(&tpl, &company, &w.name, &reference, &t.title, &client, mine.len(), &watch_lines(&mine));
                    match self.queue_mail(&NewMail { kind: Some(MailKind::TicketWatch), to: to.trim().to_string(), subject: m.subject, body: m.body, invoice_id: None, ticket_id: Some(ticket), quote_version_id: None, credit_note_id: None }, None, now) {
                        Ok(id) => {
                            queued += 1;
                            (Some(id), format!("Sent to {}.", to.trim()))
                        }
                        Err(why) => (None, format!("Not sent: {why}")),
                    }
                };
                self.conn
                    .execute("INSERT INTO watch_mail_log(ticket_id, tech_id, at, updates, mail_id, note) VALUES (?1,?2,?3,?4,?5,?6)", params![ticket, w.tech_id, now, mine.len() as i64, mail_id, note])
                    .map_err(e)?;
            }
        }
        Ok(queued)
    }
}
