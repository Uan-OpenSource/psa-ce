//! Satisfaction surveys (#42). Layout 50: `survey_settings` (one row: on/off, the throttle in
//! days, the low-score line), `surveys` (one per ticket at most: who was asked, the email, the
//! answer once given, the follow-up ticket a low score opened), mail kind `survey` and intake
//! outcome `rating`. Rules: `psa_core::surveys`.

use crate::{e, Desk, NewMail, R};
use psa_core::*;
use rusqlite::{params, OptionalExtension, Transaction};

const MAIL_KIND_CHECK_47: &str = "kind TEXT NOT NULL CHECK (kind IN ('invoice','reply','reminder','test','escalation','quote'))";
const MAIL_KIND_CHECK_50: &str = "kind TEXT NOT NULL CHECK (kind IN ('invoice','reply','reminder','test','escalation','quote','survey'))";
const INTAKE_OUTCOME_43: &str = "outcome TEXT NOT NULL CHECK (outcome IN ('ticket','reply','unsorted','assigned','discarded','skipped'))";
const INTAKE_OUTCOME_50: &str = "outcome TEXT NOT NULL CHECK (outcome IN ('ticket','reply','unsorted','assigned','discarded','skipped','rating'))";

pub(crate) fn layout50(tx: &Transaction) -> rusqlite::Result<()> {
    tx.execute_batch(
        r#"
CREATE TABLE survey_settings (
  id INTEGER PRIMARY KEY CHECK (id = 1),
  enabled INTEGER NOT NULL DEFAULT 0,
  throttle_days INTEGER NOT NULL DEFAULT 14 CHECK (throttle_days BETWEEN 1 AND 365),
  low_score INTEGER NOT NULL DEFAULT 2 CHECK (low_score BETWEEN 1 AND 4)
);
INSERT INTO survey_settings(id) VALUES (1);
CREATE TABLE surveys (
  id INTEGER PRIMARY KEY,
  ticket_id INTEGER NOT NULL UNIQUE REFERENCES tickets(id),
  contact_id INTEGER NOT NULL REFERENCES contacts(id),
  mail_id INTEGER REFERENCES mail_log(id),
  sent_at INTEGER NOT NULL,
  rating INTEGER CHECK (rating BETWEEN 1 AND 5),
  comment TEXT NOT NULL DEFAULT '',
  answered_at INTEGER,
  follow_up_ticket_id INTEGER REFERENCES tickets(id)
);
CREATE INDEX surveys_contact ON surveys(contact_id, sent_at);
CREATE INDEX surveys_sent ON surveys(sent_at);
CREATE TRIGGER surveys_no_delete BEFORE DELETE ON surveys BEGIN SELECT RAISE(ABORT, 'surveys are kept'); END;
CREATE TRIGGER surveys_first_answer BEFORE UPDATE OF rating, comment, answered_at ON surveys WHEN OLD.rating IS NOT NULL
BEGIN SELECT RAISE(ABORT, 'a survey keeps its first answer'); END;
"#,
    )?;
    crate::escalations::rewrite_table_check(tx, "mail_log", MAIL_KIND_CHECK_47, MAIL_KIND_CHECK_50)?;
    crate::escalations::rewrite_table_check(tx, "intake_messages", INTAKE_OUTCOME_43, INTAKE_OUTCOME_50)
}

/// A ticket's survey for the ticket page: (asked whom, when, rating, comment, follow-up).
#[derive(Debug, Clone, PartialEq)]
pub struct TicketSurvey {
    pub contact: String,
    pub sent_at: Ts,
    pub rating: Option<i64>,
    pub comment: String,
    pub answered_at: Option<Ts>,
    pub follow_up_ticket_id: Option<Id>,
}

impl Desk {
    pub fn survey_settings(&self) -> R<SurveySettings> {
        self.conn
            .query_row("SELECT enabled, throttle_days, low_score FROM survey_settings WHERE id=1", [], |r| Ok(SurveySettings { enabled: r.get::<_, i64>(0)? != 0, throttle_days: r.get(1)?, low_score: r.get(2)? }))
            .map_err(e)
    }

    pub fn set_survey_settings(&mut self, s: &SurveySettings) -> R<()> {
        validate_survey_settings(s)?;
        self.conn.execute("UPDATE survey_settings SET enabled=?1, throttle_days=?2, low_score=?3 WHERE id=1", params![s.enabled, s.throttle_days, s.low_score]).map_err(e)?;
        Ok(())
    }

    /// The address a rating is sent back to: the Reply-To, else the From address.
    fn survey_reply_address(&self) -> R<Option<String>> {
        let (m, _) = self.mail_settings()?;
        if !m.configured() {
            return Ok(None);
        }
        let a = if m.reply_to.trim().is_empty() { m.from_address.trim() } else { m.reply_to.trim() };
        Ok((!a.is_empty()).then(|| a.to_string()))
    }

    /// Asks the ticket's contact for a rating when the rules allow (rule 1); Ok(None) when not.
    /// Called after a ticket first moves to Resolved; never fails the status change.
    pub fn maybe_survey(&mut self, ticket_id: Id, now: Ts) -> R<Option<Id>> {
        let s = self.survey_settings()?;
        if !s.enabled {
            return Ok(None);
        }
        let done: bool = self.conn.query_row("SELECT COUNT(*) FROM surveys WHERE ticket_id=?1", [ticket_id], |r| r.get::<_, i64>(0)).map_err(e)? > 0;
        if done {
            return Ok(None);
        }
        let t = self.ticket(ticket_id)?;
        let Some(contact_id) = t.contact_id else { return Ok(None) };
        let Some(contact) = self.contacts(t.client_id)?.into_iter().find(|c| c.id == contact_id) else { return Ok(None) };
        if validate_address(&contact.email).is_err() {
            return Ok(None);
        }
        let last: Option<Ts> = self.conn.query_row("SELECT MAX(sent_at) FROM surveys WHERE contact_id=?1", [contact_id], |r| r.get(0)).map_err(e)?;
        if !may_survey(last, now, s.throttle_days) {
            return Ok(None);
        }
        let Some(reply) = self.survey_reply_address()? else { return Ok(None) };
        let reference = self.reference(t.number);
        let tpl = self.mail_template(MailTemplateKind::Survey)?;
        let m = compose_survey(&tpl, &self.company()?.name, &contact.name, &reference, &t.title, &reply);
        let (subject, body) = (m.subject, m.body);
        let mail = self.queue_mail(&NewMail { kind: Some(MailKind::Survey), to: contact.email.clone(), subject, body, ticket_id: Some(ticket_id), ..Default::default() }, None, now)?;
        self.conn
            .execute("INSERT INTO surveys(ticket_id, contact_id, mail_id, sent_at) VALUES (?1,?2,?3,?4)", params![ticket_id, contact_id, mail, now])
            .map_err(e)?;
        Ok(Some(self.conn.last_insert_rowid()))
    }

    /// Records a rating from intake (rule 3) and, for a low score, opens the follow-up (rule 4).
    /// Ok(false) when the ticket has no survey or it is already answered.
    pub fn record_survey_answer(&mut self, ticket_id: Id, rating: i64, comment: &str, now: Ts) -> R<bool> {
        if !(1..=5).contains(&rating) {
            return Err("A rating is 1 to 5.".into());
        }
        let row: Option<(Id, Option<i64>)> = self.conn.query_row("SELECT id, rating FROM surveys WHERE ticket_id=?1", [ticket_id], |r| Ok((r.get(0)?, r.get(1)?))).optional().map_err(e)?;
        let Some((sid, None)) = row else { return Ok(false) };
        let comment = survey_comment(comment);
        self.conn.execute("UPDATE surveys SET rating=?2, comment=?3, answered_at=?4 WHERE id=?1", params![sid, rating, comment, now]).map_err(e)?;
        let s = self.survey_settings()?;
        if rating <= s.low_score {
            let t = self.ticket(ticket_id)?;
            let manager: Option<Id> = self.conn.query_row("SELECT manager_id FROM board_managers WHERE board_id=?1", [t.board_id], |r| r.get(0)).optional().map_err(e)?.flatten();
            let reference = self.reference(t.number);
            let description = if comment.is_empty() {
                format!("The contact rated {reference} {rating} out of 5 with no comment. Call them to find out what went wrong.")
            } else {
                format!("The contact rated {reference} {rating} out of 5 and wrote:\n\n{comment}")
            };
            let nt = NewTicket {
                client_id: t.client_id,
                contact_id: t.contact_id,
                title: follow_up_title(rating, &reference, &t.title),
                priority_id: Some(Priority::High.builtin_id()).filter(|p| self.check_priority_usable(*p).is_ok()),
                assign: manager.map(Assign::Tech).unwrap_or(Assign::Unassigned),
                description,
                board_id: Some(t.board_id),
                category_id: None,
            };
            let f = self.create_ticket(&nt, None, now)?;
            self.link_tickets(ticket_id, f, None, now).ok();
            self.conn.execute("UPDATE surveys SET follow_up_ticket_id=?2 WHERE id=?1", params![sid, f]).map_err(e)?;
        }
        Ok(true)
    }

    pub fn ticket_survey(&self, ticket_id: Id) -> R<Option<TicketSurvey>> {
        self.conn
            .query_row(
                "SELECT c.name, s.sent_at, s.rating, s.comment, s.answered_at, s.follow_up_ticket_id FROM surveys s JOIN contacts c ON c.id = s.contact_id WHERE s.ticket_id=?1",
                [ticket_id],
                |r| Ok(TicketSurvey { contact: r.get(0)?, sent_at: r.get(1)?, rating: r.get(2)?, comment: r.get(3)?, answered_at: r.get(4)?, follow_up_ticket_id: r.get(5)? }),
            )
            .optional()
            .map_err(e)
    }

    /// Surveys sent in the range with their tickets (Reports > Satisfaction).
    pub fn report_surveys(&self, from: NaiveDate, to: NaiveDate) -> R<Vec<RepSurvey>> {
        let (a, b) = self.report_bounds(from, to)?;
        let mut st = self
            .conn
            .prepare("SELECT s.ticket_id, c.name, s.sent_at, s.rating, s.comment FROM surveys s JOIN contacts c ON c.id = s.contact_id WHERE s.sent_at >= ?1 AND s.sent_at < ?2 ORDER BY s.sent_at, s.id")
            .map_err(e)?;
        let rows = st
            .query_map(params![a, b], |r| Ok((r.get::<_, Id>(0)?, r.get::<_, String>(1)?, r.get::<_, Ts>(2)?, r.get::<_, Option<i64>>(3)?, r.get::<_, String>(4)?)))
            .map_err(e)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(e)?;
        let mut out = vec![];
        for (tid, contact, sent_at, rating, comment) in rows {
            if let Some(ticket) = self.rep_ticket(tid)? {
                out.push(RepSurvey { ticket, contact, sent_at, rating, comment });
            }
        }
        Ok(out)
    }
}
