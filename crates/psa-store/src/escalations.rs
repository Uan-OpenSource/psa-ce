//! Per-status SLA pause and escalation levels (#30). Layout 34: `board_managers` (a board's
//! manager and escalation email) and `sla_escalations` (one per ticket, clock and level; never
//! deleted; only `seen_at` changes). The pause setting is `settings.sla_pause`. Rules in words:
//! `psa_core::sla`. The server's beat calls `escalate_due`.

use crate::mail::NewMail;
use crate::{e, Desk, R};
use psa_core::*;
use rusqlite::{params, Connection, OptionalExtension, Transaction};

/// The send log's kinds before layout 36, and after (#62: escalations get their own kind).
pub(crate) const MAIL_KIND_CHECK_35: &str = "kind TEXT NOT NULL CHECK (kind IN ('invoice','reply','reminder','test'))";
const MAIL_KIND_CHECK_36: &str = "kind TEXT NOT NULL CHECK (kind IN ('invoice','reply','reminder','test','escalation'))";

/// Layout 36 (#62): people's own email address, and the send log's kind Escalation. SQLite
/// cannot alter a CHECK, so the table's stored text is rewritten in this transaction (after the
/// upgrade's backup): no row is touched, triggers and foreign keys stay.
pub(crate) fn layout36(tx: &Transaction) -> rusqlite::Result<()> {
    tx.execute_batch("ALTER TABLE techs ADD COLUMN email TEXT NOT NULL DEFAULT '';")?;
    rewrite_table_check(tx, "mail_log", MAIL_KIND_CHECK_35, MAIL_KIND_CHECK_36)
}

/// Replaces `old` with `new` in a table's stored CREATE text (exactly once).
pub(crate) fn rewrite_table_check(tx: &Transaction, table: &str, old: &str, new: &str) -> rusqlite::Result<()> {
    let found: i64 = tx.query_row("SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name=?1 AND instr(sql, ?2) > 0", params![table, old], |r| r.get(0))?;
    if found != 1 {
        return Err(rusqlite::Error::InvalidParameterName(format!("the {table} table does not have the expected rule")));
    }
    let v: i64 = tx.query_row("PRAGMA schema_version", [], |r| r.get(0))?;
    tx.execute_batch("PRAGMA writable_schema=ON;")?;
    tx.execute("UPDATE sqlite_master SET sql=replace(sql, ?1, ?2) WHERE type='table' AND name=?3", params![old, new, table])?;
    tx.execute_batch(&format!("PRAGMA schema_version={}; PRAGMA writable_schema=OFF;", v + 1))?;
    Ok(())
}

pub(crate) fn layout34(tx: &Transaction) -> rusqlite::Result<()> {
    tx.execute_batch(
        r#"
CREATE TABLE board_managers (
  board_id INTEGER PRIMARY KEY REFERENCES boards(id),
  manager_id INTEGER REFERENCES techs(id),
  email TEXT NOT NULL DEFAULT ''
);
CREATE TABLE sla_escalations (
  id INTEGER PRIMARY KEY,
  ticket_id INTEGER NOT NULL REFERENCES tickets(id),
  clock TEXT NOT NULL CHECK (clock IN ('response','resolution')),
  level INTEGER NOT NULL CHECK (level BETWEEN 1 AND 3),
  at INTEGER NOT NULL,
  due_at INTEGER,
  manager_id INTEGER REFERENCES techs(id),
  mail_id INTEGER REFERENCES mail_log(id),
  note TEXT NOT NULL DEFAULT '',
  seen_at INTEGER,
  UNIQUE (ticket_id, clock, level)
);
CREATE INDEX sla_escalations_manager ON sla_escalations(manager_id, seen_at);
CREATE TRIGGER sla_escalations_no_delete BEFORE DELETE ON sla_escalations BEGIN SELECT RAISE(ABORT, 'escalations are history'); END;
CREATE TRIGGER sla_escalations_fixed BEFORE UPDATE OF ticket_id, clock, level, at, due_at, manager_id, mail_id, note ON sla_escalations
BEGIN SELECT RAISE(ABORT, 'an escalation keeps what happened; only seen changes'); END;
"#,
    )
}

pub(crate) fn sla_pause_in(conn: &Connection) -> rusqlite::Result<SlaPause> {
    // From layout 61 the setting lives on the built-in status rows (#77).
    if crate::workflow::ready(conn)? {
        let mut st = conn.prepare("SELECT base FROM ticket_statuses WHERE builtin=1 AND pauses_sla=1 AND base IN ('open','waiting_on_client','waiting_on_vendor')")?;
        let keys = st.query_map([], |r| r.get::<_, String>(0))?.collect::<Result<Vec<_>, _>>()?;
        return Ok(SlaPause { statuses: PAUSABLE.into_iter().filter(|s| keys.iter().any(|k| k == s.key())).collect() });
    }
    let v: Option<String> = conn.query_row("SELECT value FROM settings WHERE key='sla_pause'", [], |r| r.get(0)).optional()?;
    Ok(v.map(|s| SlaPause::from_key(&s)).unwrap_or_default())
}

impl Desk {
    pub fn sla_pause(&self) -> R<SlaPause> {
        sla_pause_in(&self.conn).map_err(e)
    }

    /// Sets which statuses pause the clock and works every open ticket's deadlines out again.
    pub fn set_sla_pause(&mut self, p: &SlaPause) -> R<()> {
        validate_pause(p)?;
        let tx = self.conn.transaction().map_err(e)?;
        for s in PAUSABLE {
            tx.execute("UPDATE ticket_statuses SET pauses_sla=?2 WHERE builtin=1 AND base=?1", params![s.key(), p.statuses.contains(&s)]).map_err(e)?;
        }
        crate::recompute_sla(&tx, None).map_err(e)?;
        tx.commit().map_err(e)
    }

    pub fn board_managers(&self) -> R<Vec<BoardManager>> {
        let mut st = self.conn.prepare("SELECT b.id, m.manager_id, COALESCE(m.email, '') FROM boards b LEFT JOIN board_managers m ON m.board_id = b.id ORDER BY b.id").map_err(e)?;
        let v = st.query_map([], |r| Ok(BoardManager { board_id: r.get(0)?, manager_id: r.get(1)?, email: r.get(2)? })).map_err(e)?.collect::<Result<Vec<_>, _>>().map_err(e)?;
        Ok(v)
    }

    pub fn set_board_manager(&mut self, m: &BoardManager) -> R<()> {
        self.board(m.board_id)?;
        if let Some(p) = m.manager_id {
            let ok: bool = self.conn.query_row("SELECT EXISTS (SELECT 1 FROM techs WHERE id=?1 AND active=1)", [p], |r| r.get(0)).map_err(e)?;
            if !ok {
                return Err("Choose an active person as the board's manager.".into());
            }
        }
        let email = m.email.trim();
        if !email.is_empty() {
            validate_address(email)?;
        }
        self.conn
            .execute(
                "INSERT INTO board_managers(board_id, manager_id, email) VALUES (?1,?2,?3) ON CONFLICT(board_id) DO UPDATE SET manager_id=excluded.manager_id, email=excluded.email",
                params![m.board_id, m.manager_id, email],
            )
            .map_err(e)?;
        Ok(())
    }

    /// Escalates every open ticket whose running clock has reached a level it has not yet:
    /// records each level, and emails once for the highest new level of each clock: to the
    /// board manager's own address, else the board's escalation email (#62). Returns how many
    /// escalations were recorded.
    pub fn escalate_due(&mut self, now: Ts) -> R<usize> {
        let ids: Vec<Id> = {
            let mut st = self.conn.prepare("SELECT id FROM tickets WHERE status NOT IN ('resolved','closed') ORDER BY id").map_err(e)?;
            let v = st.query_map([], |r| r.get(0)).map_err(e)?.collect::<Result<Vec<_>, _>>().map_err(e)?;
            v
        };
        let mut made = 0;
        for id in ids {
            let t = self.ticket(id)?;
            let (_, _, clocks) = crate::ticket_clocks(&self.conn, &t, now).map_err(e)?;
            let (manager, email): (Option<Id>, String) = self
                .conn
                .query_row(
                    "SELECT m.manager_id, CASE WHEN COALESCE(p.email, '') <> '' THEN p.email ELSE m.email END
                     FROM board_managers m LEFT JOIN techs p ON p.id = m.manager_id AND p.active = 1 WHERE m.board_id=?1",
                    [t.board_id],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()
                .map_err(e)?
                .unwrap_or((None, String::new()));
            for (kind, c) in [(SlaKind::Response, clocks.response), (SlaKind::Resolution, clocks.resolution)] {
                let done: Vec<i64> = {
                    let mut st = self.conn.prepare("SELECT level FROM sla_escalations WHERE ticket_id=?1 AND clock=?2").map_err(e)?;
                    let v = st.query_map(params![id, kind.key()], |r| r.get(0)).map_err(e)?.collect::<Result<Vec<_>, _>>().map_err(e)?;
                    v
                };
                let new: Vec<i64> = escalation_levels(&c).into_iter().filter(|l| !done.contains(l)).collect();
                let Some(&top) = new.iter().max() else { continue };
                let (mail, note) = if email.is_empty() {
                    (None, String::from("No email: neither the manager nor the board has an address."))
                } else {
                    let reference = self.reference(t.number);
                    let tpl = self.mail_template(MailTemplateKind::Escalation)?;
                    let used_percent = if c.target_min > 0 { c.used_min * 100 / c.target_min } else { 0 };
                    let m = render_mail(MailTemplateKind::Escalation, &tpl, &escalation_values(&reference, &t.title, kind.key(), escalation_percent(top), used_percent, c.used_min, c.target_min, top));
                    let (subject, body) = (m.subject, m.body);
                    match self.queue_mail(&NewMail { kind: Some(MailKind::Escalation), to: email.clone(), subject, body, invoice_id: None, ticket_id: Some(id), quote_version_id: None, credit_note_id: None }, None, now) {
                        Ok(m) => (Some(m), String::new()),
                        Err(why) => (None, format!("Not emailed: {why}")),
                    }
                };
                self.auto_emit(Trigger::SlaAtRisk, id, None, now);
                for l in new {
                    let (m, n) = if l == top { (mail, note.as_str()) } else { (None, "A higher level was reached at the same time.") };
                    self.conn
                        .execute(
                            "INSERT INTO sla_escalations(ticket_id, clock, level, at, due_at, manager_id, mail_id, note) VALUES (?1,?2,?3,?4,?5,?6,?7,?8)",
                            params![id, kind.key(), l, now, c.due_at, manager, m, n],
                        )
                        .map_err(e)?;
                    made += 1;
                }
            }
        }
        Ok(made)
    }

    fn escalations_where(&self, filter: &str, arg: Id) -> R<Vec<Escalation>> {
        let sql = format!(
            "SELECT x.id, x.ticket_id, t.number, t.title, c.name, x.clock, x.level, x.at, x.due_at, x.manager_id, x.note, x.seen_at IS NOT NULL
             FROM sla_escalations x JOIN tickets t ON t.id = x.ticket_id JOIN clients c ON c.id = t.client_id WHERE {filter} ORDER BY x.at DESC, x.id DESC LIMIT 200"
        );
        let mut st = self.conn.prepare(&sql).map_err(e)?;
        let rows = st
            .query_map([arg], |r| {
                Ok((
                    r.get::<_, Id>(0)?,
                    r.get::<_, Id>(1)?,
                    r.get::<_, i64>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                    r.get::<_, String>(5)?,
                    r.get::<_, i64>(6)?,
                    r.get::<_, Ts>(7)?,
                    r.get::<_, Option<Ts>>(8)?,
                    r.get::<_, Option<Id>>(9)?,
                    r.get::<_, String>(10)?,
                    r.get::<_, bool>(11)?,
                ))
            })
            .map_err(e)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(e)?;
        Ok(rows
            .into_iter()
            .map(|(id, ticket_id, number, title, client, clock, level, at, due_at, manager_id, note, seen)| Escalation {
                id,
                ticket_id,
                reference: self.reference(number),
                title,
                client,
                clock: SlaKind::from_key(&clock).unwrap_or(SlaKind::Resolution),
                level,
                at,
                due_at,
                manager_id,
                note,
                seen,
            })
            .collect())
    }

    /// A manager's escalations, newest first.
    pub fn my_escalations(&self, manager: Id) -> R<Vec<Escalation>> {
        self.escalations_where("x.manager_id = ?1", manager)
    }

    pub fn ticket_escalations(&self, ticket: Id) -> R<Vec<Escalation>> {
        self.escalations_where("x.ticket_id = ?1", ticket)
    }

    pub fn unseen_escalations(&self, manager: Id) -> R<i64> {
        self.conn.query_row("SELECT COUNT(*) FROM sla_escalations WHERE manager_id=?1 AND seen_at IS NULL", [manager], |r| r.get(0)).map_err(e)
    }

    pub fn mark_escalations_seen(&mut self, manager: Id, now: Ts) -> R<usize> {
        self.conn.execute("UPDATE sla_escalations SET seen_at=?2 WHERE manager_id=?1 AND seen_at IS NULL", params![manager, now]).map_err(e)
    }
}
