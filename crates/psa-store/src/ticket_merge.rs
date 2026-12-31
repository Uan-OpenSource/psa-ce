//! Merging tickets and the queue's columns (#80), the storage. Layout 63: `tickets.merged_into`
//! (a merged ticket points at its survivor), `ticket_merges` (append-only: who, when, what
//! the merge brought), triggers that make a merged ticket read-only and a merge permanent,
//! and `queue_columns` (a person's choice of columns, saved on the server).
//!
//! Nothing is moved when tickets merge: notes, status changes, time and charges stay on the
//! ticket where they were made (locked time and invoiced charges are never touched). The
//! survivor's views and totals read the group (itself and the tickets merged into it), and
//! charging time of a merged ticket is done on the survivor.

use crate::{e, Desk, R};
use psa_core::*;
use rusqlite::{params, OptionalExtension, Transaction};

/// The tickets that count as ticket `t`: itself and those merged into it (SQL on `tickets t`).
pub(crate) const GROUP_OF_T: &str = "(SELECT g.id FROM tickets g WHERE g.id = t.id OR g.merged_into = t.id)";

pub(crate) fn layout63(tx: &Transaction) -> rusqlite::Result<()> {
    tx.execute_batch(
        r#"
ALTER TABLE tickets ADD COLUMN merged_into INTEGER REFERENCES tickets(id);
CREATE INDEX tickets_merged_into ON tickets(merged_into) WHERE merged_into IS NOT NULL;
CREATE TABLE ticket_merges (
  id INTEGER PRIMARY KEY,
  source_id INTEGER NOT NULL UNIQUE REFERENCES tickets(id),
  survivor_id INTEGER NOT NULL REFERENCES tickets(id),
  by_id INTEGER REFERENCES techs(id),
  at INTEGER NOT NULL,
  notes INTEGER NOT NULL,
  minutes INTEGER NOT NULL,
  charges INTEGER NOT NULL,
  charge_total INTEGER NOT NULL,
  CHECK (source_id <> survivor_id)
);
CREATE TRIGGER ticket_merges_no_update BEFORE UPDATE ON ticket_merges BEGIN SELECT RAISE(ABORT, 'a merge is permanent'); END;
CREATE TRIGGER ticket_merges_no_delete BEFORE DELETE ON ticket_merges BEGIN SELECT RAISE(ABORT, 'a merge is permanent'); END;
-- A merge points one ticket at another unmerged ticket of the same client, once.
CREATE TRIGGER tickets_merge_target BEFORE UPDATE OF merged_into ON tickets
WHEN NEW.merged_into IS NOT NULL AND (NEW.merged_into = NEW.id
   OR OLD.merged_into IS NOT NULL
   OR (SELECT client_id FROM tickets WHERE id = NEW.merged_into) IS NOT NEW.client_id
   OR (SELECT merged_into FROM tickets WHERE id = NEW.merged_into) IS NOT NULL
   OR EXISTS (SELECT 1 FROM tickets WHERE merged_into = NEW.id))
BEGIN SELECT RAISE(ABORT, 'a merge needs two unmerged tickets of one client and is permanent'); END;
CREATE TRIGGER tickets_merge_never_undone BEFORE UPDATE OF merged_into ON tickets
WHEN OLD.merged_into IS NOT NULL AND NEW.merged_into IS NOT OLD.merged_into
BEGIN SELECT RAISE(ABORT, 'a merge is permanent'); END;
-- A merged ticket is closed and read-only: work goes on the ticket it was merged into.
CREATE TRIGGER tickets_merged_read_only BEFORE UPDATE OF status, status_id, priority, priority_id, prio_rank, assignee_id, title, contact_id, board_id, category_id, due_at, reply, client_id ON tickets
WHEN OLD.merged_into IS NOT NULL
BEGIN SELECT RAISE(ABORT, 'TICKET_MERGED'); END;
CREATE TRIGGER notes_not_on_merged BEFORE INSERT ON notes
WHEN (SELECT merged_into FROM tickets WHERE id = NEW.ticket_id) IS NOT NULL
BEGIN SELECT RAISE(ABORT, 'TICKET_MERGED'); END;
CREATE TRIGGER time_not_on_merged BEFORE INSERT ON time_entries
WHEN (SELECT merged_into FROM tickets WHERE id = NEW.ticket_id) IS NOT NULL
BEGIN SELECT RAISE(ABORT, 'TICKET_MERGED'); END;
CREATE TRIGGER charges_not_on_merged BEFORE INSERT ON charges
WHEN NEW.ticket_id IS NOT NULL AND (SELECT merged_into FROM tickets WHERE id = NEW.ticket_id) IS NOT NULL
BEGIN SELECT RAISE(ABORT, 'TICKET_MERGED'); END;
CREATE TRIGGER tags_not_on_merged BEFORE INSERT ON ticket_tags
WHEN (SELECT merged_into FROM tickets WHERE id = NEW.ticket_id) IS NOT NULL
BEGIN SELECT RAISE(ABORT, 'TICKET_MERGED'); END;

CREATE TABLE queue_columns (
  tech_id INTEGER PRIMARY KEY REFERENCES techs(id),
  columns TEXT NOT NULL,
  at INTEGER NOT NULL
);
"#,
    )?;
    // Merging is the daily work of a manager and a technician (not finance).
    crate::charges::grant_perms(tx, &[(2, Permission::Do(Action::MergeTickets)), (3, Permission::Do(Action::MergeTickets))])
}

/// One ticket a duplicate can be merged into.
#[derive(Debug, Clone, PartialEq)]
pub struct MergeCandidate {
    pub id: Id,
    pub reference: String,
    pub title: String,
    pub status: String,
}

impl Desk {
    // ---------------------------------------------------------------- queue columns

    /// A person's queue columns: their saved choice, else the standard queue.
    pub fn queue_columns(&self, tech: Option<Id>) -> R<Vec<String>> {
        let Some(tech) = tech else { return Ok(standard_queue_columns()) };
        let saved: Option<String> = self.conn.query_row("SELECT columns FROM queue_columns WHERE tech_id=?1", [tech], |r| r.get(0)).optional().map_err(e)?;
        Ok(saved.map(|s| read_queue_columns(&s)).unwrap_or_else(standard_queue_columns))
    }

    /// Saves a person's choice after checking it. Returns what was saved.
    pub fn set_queue_columns(&mut self, tech: Id, keys: &[String], now: Ts) -> R<Vec<String>> {
        let ok = validate_queue_columns(keys)?;
        self.conn
            .execute(
                "INSERT INTO queue_columns(tech_id, columns, at) VALUES (?1,?2,?3) ON CONFLICT(tech_id) DO UPDATE SET columns=excluded.columns, at=excluded.at",
                params![tech, ok.join(","), now],
            )
            .map_err(e)?;
        Ok(ok)
    }

    /// Back to the standard queue.
    pub fn reset_queue_columns(&mut self, tech: Id) -> R<Vec<String>> {
        self.conn.execute("DELETE FROM queue_columns WHERE tech_id=?1", [tech]).map_err(e)?;
        Ok(standard_queue_columns())
    }

    // ---------------------------------------------------------------- merging

    /// A ticket's notes, status changes, time and reply changes, oldest first (what a merged
    /// ticket adds to its survivor's timeline).
    pub(crate) fn ticket_history_of(&self, id: Id) -> R<(Vec<Note>, Vec<StatusChange>, Vec<TimeEntry>, Vec<ReplyChange>)> {
        let mut st = self.conn.prepare("SELECT id, ticket_id, author_id, body, internal, at, kind FROM notes WHERE ticket_id=?1 ORDER BY at, id").map_err(e)?;
        let notes = st
            .query_map([id], |r| {
                Ok(Note { id: r.get(0)?, ticket_id: r.get(1)?, author_id: r.get(2)?, body: r.get(3)?, internal: r.get(4)?, at: r.get(5)?, kind: r.get::<_, Option<String>>(6)?.and_then(|k| UpdateKind::from_key(&k)) })
            })
            .map_err(e)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(e)?;
        let rows = self.status_defs()?;
        let chip = |key: String, row: Option<Id>| {
            let base = Status::from_key(&key).unwrap_or(Status::Open);
            let d = rows.iter().find(|d| Some(d.id) == row).or_else(|| rows.iter().find(|d| d.id == base.builtin_id())).cloned().unwrap_or_else(|| builtin_status_defs().remove(1));
            Chip { id: d.id, name: d.name, colour: d.colour }
        };
        let mut st = self
            .conn
            .prepare("SELECT id, ticket_id, by_id, from_status, to_status, at, from_status_id, to_status_id FROM status_changes WHERE ticket_id=?1 ORDER BY at, id")
            .map_err(e)?;
        let changes = st
            .query_map([id], |r| Ok(StatusChange { id: r.get(0)?, ticket_id: r.get(1)?, by_id: r.get(2)?, from: chip(r.get(3)?, r.get(6)?), to: chip(r.get(4)?, r.get(7)?), at: r.get(5)? }))
            .map_err(e)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(e)?;
        let mut st = self.conn.prepare(&format!("SELECT {} FROM time_entries WHERE ticket_id=?1 ORDER BY started_at, id", crate::TIME_COLS)).map_err(e)?;
        let time = st.query_map([id], crate::time_from_row).map_err(e)?.collect::<Result<Vec<_>, _>>().map_err(e)?;
        Ok((notes, changes, time, self.reply_changes(id)?))
    }

    fn merge_side(&self, id: Id) -> R<MergeSide> {
        let t = self.ticket(id)?;
        let kind = self.status_defs()?.into_iter().find(|s| s.id == t.status_id).map(|s| s.kind).unwrap_or(StatusKind::Open);
        let merged_into: Option<Id> = self.conn.query_row("SELECT merged_into FROM tickets WHERE id=?1", [id], |r| r.get(0)).map_err(e)?;
        Ok(MergeSide { id, reference: self.numbering.format(t.number), client_id: t.client_id, client_name: self.client(t.client_id)?.name, merged_into, status_kind: kind, survivor_of_others: self.conn.query_row("SELECT EXISTS (SELECT 1 FROM tickets WHERE merged_into=?1)", [id], |r| r.get(0)).map_err(e)? })
    }

    /// The tickets merged into this one, oldest merge first.
    pub fn merged_sources(&self, survivor: Id) -> R<Vec<Id>> {
        let mut st = self.conn.prepare("SELECT source_id FROM ticket_merges WHERE survivor_id=?1 ORDER BY id").map_err(e)?;
        let v = st.query_map([survivor], |r| r.get(0)).map_err(e)?.collect::<Result<Vec<Id>, _>>().map_err(e)?;
        Ok(v)
    }

    /// The ticket this one was merged into, if it was.
    pub fn merged_into(&self, id: Id) -> R<Option<MergedRef>> {
        let target: Option<Id> = self.conn.query_row("SELECT merged_into FROM tickets WHERE id=?1", [id], |r| r.get(0)).optional().map_err(e)?.flatten();
        target.map(|t| self.merged_ref(t)).transpose()
    }

    pub fn merged_ref(&self, id: Id) -> R<MergedRef> {
        let t = self.ticket(id)?;
        Ok(MergedRef { id, reference: self.numbering.format(t.number), title: t.title })
    }

    /// What merging `source` brings to the survivor.
    pub fn merge_counts(&self, source: Id) -> R<MergeCounts> {
        let notes: i64 = self.conn.query_row("SELECT COUNT(*) FROM notes WHERE ticket_id=?1", [source], |r| r.get(0)).map_err(e)?;
        let minutes: i64 = self
            .conn
            .query_row("SELECT COALESCE(SUM((COALESCE(ended_at, started_at) - started_at + 59) / 60), 0) FROM time_entries WHERE ticket_id=?1", [source], |r| r.get(0))
            .map_err(e)?;
        let (charges, charge_total): (i64, i64) = self
            .conn
            .query_row("SELECT COUNT(*), COALESCE(SUM(amount), 0) FROM charges WHERE ticket_id=?1 AND removed=0", [source], |r| Ok((r.get(0)?, r.get(1)?)))
            .map_err(e)?;
        Ok(MergeCounts { notes, minutes, charges, charge_total })
    }

    /// The tickets of the same client that `source` could be merged into, matching the text in
    /// the reference or title; open tickets first.
    pub fn merge_candidates(&self, source: Id, text: &str, limit: usize) -> R<Vec<MergeCandidate>> {
        let side = self.merge_side(source)?;
        let q = text.trim().to_lowercase();
        let rows = self.status_defs()?;
        let mut st = self
            .conn
            .prepare("SELECT id FROM tickets WHERE client_id=?1 AND id<>?2 AND merged_into IS NULL ORDER BY (status IN ('resolved','closed')), updated_at DESC, id DESC")
            .map_err(e)?;
        let ids = st.query_map(params![side.client_id, source], |r| r.get::<_, Id>(0)).map_err(e)?.collect::<Result<Vec<_>, _>>().map_err(e)?;
        let mut out = Vec::new();
        for id in ids {
            let t = self.ticket(id)?;
            let kind = rows.iter().find(|s| s.id == t.status_id);
            if kind.is_some_and(|s| s.kind == StatusKind::Closed) {
                continue;
            }
            let reference = self.numbering.format(t.number);
            if !q.is_empty() && !reference.to_lowercase().contains(&q) && !t.title.to_lowercase().contains(&q) {
                continue;
            }
            out.push(MergeCandidate { id, reference, title: t.title, status: kind.map(|s| s.name.clone()).unwrap_or_default() });
            if out.len() >= limit {
                break;
            }
        }
        Ok(out)
    }

    /// The refusal for merging, or None, and what the merge brings.
    pub fn merge_preview(&self, source: Id, target: Id) -> R<(Option<String>, MergeCounts)> {
        let (s, t) = (self.merge_side(source)?, self.merge_side(target)?);
        let running: bool = self.conn.query_row("SELECT EXISTS (SELECT 1 FROM time_entries WHERE ticket_id=?1 AND ended_at IS NULL)", [source], |r| r.get(0)).map_err(e)?;
        Ok((merge_refusal(&s, &t, running), self.merge_counts(source)?))
    }

    /// Merges `source` into `target`: one transaction. The source is closed (its board's
    /// Resolved and Closed rows as ordinary status changes), both get an internal note, its tags
    /// are added to the survivor and it points at the survivor for good.
    pub fn merge_tickets(&mut self, source: Id, target: Id, by: Option<Id>, now: Ts) -> R<MergeCounts> {
        let (refusal, counts) = self.merge_preview(source, target)?;
        if let Some(why) = refusal {
            return Err(why);
        }
        let (src, tgt) = (self.ticket(source)?, self.ticket(target)?);
        let who = by.and_then(|b| self.tech_name(Some(b))).unwrap_or_else(|| "someone".into());
        let all = self.status_defs()?;
        let from = all.iter().find(|s| s.id == src.status_id).cloned().ok_or("That ticket's status does not exist.")?;
        let steps = if from.kind == StatusKind::Closed { vec![] } else { resolve_close_rows(&all, src.board_id, &from)? };
        if !steps.is_empty() {
            self.children_allow(source, Status::Resolved)?;
        }
        let (src_ref, tgt_ref) = (self.numbering.format(src.number), self.numbering.format(tgt.number));
        let tx = self.conn.transaction().map_err(e)?;
        tx.execute("INSERT INTO notes(ticket_id, author_id, body, internal, at) VALUES (?1,?2,?3,1,?4)", params![source, by, merge_note_source(&tgt_ref, &tgt.title, &who), now]).map_err(e)?;
        tx.execute("INSERT INTO notes(ticket_id, author_id, body, internal, at) VALUES (?1,?2,?3,1,?4)", params![target, by, merge_note_survivor(&src_ref, &src.title, &who), now]).map_err(e)?;
        let mut cur = from.clone();
        for to in &steps {
            validate_status_move(&cur, to)?;
            tx.execute(
                "INSERT INTO status_changes(ticket_id, by_id, from_status, to_status, at, from_status_id, to_status_id) VALUES (?1,?2,?3,?4,?5,?6,?7)",
                params![source, by, cur.base.key(), to.base.key(), now, cur.id, to.id],
            )
            .map_err(e)?;
            cur = to.clone();
        }
        tx.execute("UPDATE tickets SET status=?2, status_id=?3, updated_at=?4 WHERE id=?1", params![source, cur.base.key(), cur.id, now]).map_err(e)?;
        tx.execute("INSERT OR IGNORE INTO ticket_tags(ticket_id, tag) SELECT ?2, tag FROM ticket_tags WHERE ticket_id=?1", params![source, target]).map_err(e)?;
        // Its watchers follow the survivor too (each add is logged like any other).
        let moved: Vec<Id> = {
            let mut st = tx.prepare("SELECT tech_id FROM ticket_watchers WHERE ticket_id=?1 AND tech_id NOT IN (SELECT tech_id FROM ticket_watchers WHERE ticket_id=?2)").map_err(e)?;
            let v = st.query_map(params![source, target], |r| r.get::<_, Id>(0)).map_err(e)?.collect::<Result<Vec<_>, _>>().map_err(e)?;
            v
        };
        for w in moved {
            tx.execute("INSERT INTO ticket_watchers(ticket_id, tech_id, by_id, at) VALUES (?1,?2,?3,?4)", params![target, w, by, now]).map_err(e)?;
            tx.execute("INSERT INTO ticket_watch_log(ticket_id, tech_id, added, by_id, at) VALUES (?1,?2,1,?3,?4)", params![target, w, by, now]).map_err(e)?;
        }
        tx.execute("UPDATE tickets SET updated_at=?2 WHERE id=?1", params![target, now]).map_err(e)?;
        tx.execute(
            "INSERT INTO ticket_merges(source_id, survivor_id, by_id, at, notes, minutes, charges, charge_total) VALUES (?1,?2,?3,?4,?5,?6,?7,?8)",
            params![source, target, by, now, counts.notes, counts.minutes, counts.charges, counts.charge_total],
        )
        .map_err(e)?;
        crate::recompute_sla(&tx, Some(source)).map_err(e)?;
        tx.execute("UPDATE tickets SET merged_into=?2 WHERE id=?1", params![source, target]).map_err(e)?;
        tx.commit().map_err(e)?;
        Ok(counts)
    }
}
