//! Automations (#76), the engine. Layout 58: `automation_rules` (a rule as one row, conditions
//! and actions as JSON), `automation_events` (what happened to a ticket, queued where the change
//! is made so every way in is seen, processed once), `automation_log` (append-only: one row per
//! rule per event, with why), `automation_schedule_runs` (a daily rule runs once a day).
//! The rules of when something fires are `psa_core::automation` (pure); this file keeps the
//! rules, queues events, carries out actions as the system and writes the log.

use crate::{e, Desk, NewCharge, NewMail, NewUpdate, R};
use psa_core::*;
use rusqlite::{params, OptionalExtension, Transaction};

/// Events taken in one pass; a pass that reaches it stops and the next call goes on, so a loop
/// that slipped through the chain rules still cannot run for ever.
const PASS_LIMIT: usize = 500;

pub(crate) fn layout58(tx: &Transaction) -> rusqlite::Result<()> {
    tx.execute_batch(
        r#"
CREATE TABLE automation_rules (
  id INTEGER PRIMARY KEY,
  name TEXT NOT NULL CHECK (length(trim(name)) > 0),
  enabled INTEGER NOT NULL DEFAULT 0,
  trigger TEXT NOT NULL CHECK (trigger IN ('ticket_created','ticket_updated','status_changed','reply_received','asset_alert','sla_at_risk','schedule')),
  board_id INTEGER REFERENCES boards(id),
  position INTEGER NOT NULL DEFAULT 0,
  stop_after INTEGER NOT NULL DEFAULT 0,
  conditions TEXT NOT NULL DEFAULT '[]',
  actions TEXT NOT NULL DEFAULT '[]',
  created_at INTEGER NOT NULL,
  updated_at INTEGER NOT NULL
);
CREATE TABLE automation_events (
  id INTEGER PRIMARY KEY,
  trigger TEXT NOT NULL,
  ticket_id INTEGER NOT NULL REFERENCES tickets(id),
  from_status TEXT,
  chain TEXT NOT NULL DEFAULT '',
  created_at INTEGER NOT NULL,
  processed_at INTEGER
);
CREATE INDEX automation_events_open ON automation_events(processed_at, id);
CREATE TRIGGER automation_events_once BEFORE UPDATE OF trigger, ticket_id, from_status, chain, created_at ON automation_events
BEGIN SELECT RAISE(ABORT, 'an automation event is kept as it was'); END;
CREATE TRIGGER automation_events_taken BEFORE UPDATE OF processed_at ON automation_events WHEN OLD.processed_at IS NOT NULL
BEGIN SELECT RAISE(ABORT, 'an automation event is processed once'); END;
CREATE TABLE automation_log (
  id INTEGER PRIMARY KEY,
  at INTEGER NOT NULL,
  rule_id INTEGER NOT NULL,
  rule_name TEXT NOT NULL,
  event_id INTEGER,
  ticket_id INTEGER REFERENCES tickets(id),
  trigger TEXT NOT NULL,
  outcome TEXT NOT NULL CHECK (outcome IN ('ran','no_match','skipped','error')),
  why TEXT NOT NULL DEFAULT '',
  done TEXT NOT NULL DEFAULT ''
);
CREATE INDEX automation_log_rule ON automation_log(rule_id, id);
CREATE TRIGGER automation_log_no_update BEFORE UPDATE ON automation_log BEGIN SELECT RAISE(ABORT, 'the automation log is history'); END;
CREATE TRIGGER automation_log_no_delete BEFORE DELETE ON automation_log BEGIN SELECT RAISE(ABORT, 'the automation log is history'); END;
CREATE TABLE automation_schedule_runs (
  rule_id INTEGER NOT NULL REFERENCES automation_rules(id),
  day TEXT NOT NULL,
  PRIMARY KEY (rule_id, day)
);
"#,
    )
}

/// Layout 59 (#92): what the conditions saw and whether a run was a catch-up are kept with each
/// log line; an event knows it is a catch-up; the log may be pruned past its window (and only
/// that); the window is a setting.
pub(crate) fn layout59(tx: &Transaction) -> rusqlite::Result<()> {
    tx.execute_batch(
        r#"
ALTER TABLE automation_log ADD COLUMN facts TEXT NOT NULL DEFAULT '';
ALTER TABLE automation_log ADD COLUMN caught_up INTEGER NOT NULL DEFAULT 0;
ALTER TABLE automation_events ADD COLUMN caught_up INTEGER NOT NULL DEFAULT 0;
DROP TRIGGER automation_events_once;
CREATE TRIGGER automation_events_once BEFORE UPDATE OF trigger, ticket_id, from_status, chain, created_at, caught_up ON automation_events
BEGIN SELECT RAISE(ABORT, 'an automation event is kept as it was'); END;
CREATE TABLE automation_settings (
  id INTEGER PRIMARY KEY CHECK (id = 1),
  keep_days INTEGER NOT NULL DEFAULT 90 CHECK (keep_days BETWEEN 30 AND 3650),
  -- Lines older than this may be deleted; it is only ever moved by the pruning.
  prune_before INTEGER NOT NULL DEFAULT 0
);
INSERT INTO automation_settings(id) VALUES (1);
-- Invoice triggers (#92): the rules table is rebuilt with the wider check; the daily-run record
-- is kept aside while it is, because it points at the table.
CREATE TABLE automation_schedule_runs_keep AS SELECT * FROM automation_schedule_runs;
DROP TABLE automation_schedule_runs;
CREATE TABLE automation_rules_new (
  id INTEGER PRIMARY KEY,
  name TEXT NOT NULL CHECK (length(trim(name)) > 0),
  enabled INTEGER NOT NULL DEFAULT 0,
  trigger TEXT NOT NULL CHECK (trigger IN ('ticket_created','ticket_updated','status_changed','reply_received','asset_alert','sla_at_risk','schedule','invoice_overdue','invoice_reminder_step')),
  board_id INTEGER REFERENCES boards(id),
  position INTEGER NOT NULL DEFAULT 0,
  stop_after INTEGER NOT NULL DEFAULT 0,
  conditions TEXT NOT NULL DEFAULT '[]',
  actions TEXT NOT NULL DEFAULT '[]',
  created_at INTEGER NOT NULL,
  updated_at INTEGER NOT NULL
);
INSERT INTO automation_rules_new SELECT id, name, enabled, trigger, board_id, position, stop_after, conditions, actions, created_at, updated_at FROM automation_rules;
DROP TABLE automation_rules;
ALTER TABLE automation_rules_new RENAME TO automation_rules;
CREATE TABLE automation_schedule_runs (
  rule_id INTEGER NOT NULL REFERENCES automation_rules(id),
  day TEXT NOT NULL,
  PRIMARY KEY (rule_id, day)
);
INSERT INTO automation_schedule_runs SELECT * FROM automation_schedule_runs_keep;
DROP TABLE automation_schedule_runs_keep;
-- Which invoice a rule has run for, and at which reminder step (0: the invoice became overdue).
CREATE TABLE automation_invoice_runs (
  rule_id INTEGER NOT NULL,
  invoice_id INTEGER NOT NULL REFERENCES invoices(id),
  step_days INTEGER NOT NULL,
  at INTEGER NOT NULL,
  PRIMARY KEY (rule_id, invoice_id, step_days)
);
DROP TRIGGER automation_log_no_delete;
CREATE TRIGGER automation_log_no_delete BEFORE DELETE ON automation_log
WHEN OLD.at >= (SELECT prune_before FROM automation_settings WHERE id = 1)
BEGIN SELECT RAISE(ABORT, 'the automation log is history'); END;
"#,
    )
}

/// What a log line records about its event.
struct LogCtx {
    event: Option<Id>,
    ticket: Option<Id>,
    facts: String,
    caught_up: bool,
}

/// A log line for the screen.
#[derive(Debug, Clone, PartialEq)]
pub struct AutomationLogRow {
    pub id: Id,
    pub at: Ts,
    pub rule_id: Id,
    pub rule_name: String,
    pub ticket_id: Option<Id>,
    pub trigger: Trigger,
    /// ran, no_match, skipped or error.
    pub outcome: String,
    pub why: String,
    pub done: String,
    /// The ticket values the conditions were checked against, as they were then.
    pub facts: String,
    /// The rule's hour had passed while the server was not running; this is its one catch-up.
    pub caught_up: bool,
}

/// One ticket in a dry run.
#[derive(Debug, Clone, PartialEq)]
pub struct DryRunRow {
    pub ticket_id: Id,
    pub title: String,
    pub fires: bool,
    pub why: String,
    /// What the actions would do, one sentence each (empty when it does not fire).
    pub would: Vec<String>,
}

fn rule_from_row(r: &rusqlite::Row) -> rusqlite::Result<Rule> {
    let conditions: String = r.get("conditions")?;
    let actions: String = r.get("actions")?;
    Ok(Rule {
        id: r.get("id")?,
        name: r.get("name")?,
        enabled: r.get("enabled")?,
        trigger: Trigger::from_key(&r.get::<_, String>("trigger")?).unwrap_or(Trigger::TicketCreated),
        board_id: r.get("board_id")?,
        position: r.get("position")?,
        stop_after: r.get("stop_after")?,
        conditions: serde_json::from_str(&conditions).unwrap_or_default(),
        actions: serde_json::from_str(&actions).unwrap_or_default(),
    })
}

struct Names<'a>(&'a Desk);
impl psa_core::Names for Names<'_> {
    fn name(&self, field: CondField, id: Id) -> Option<String> {
        let sql = match field {
            CondField::Board => "SELECT name FROM boards WHERE id=?1",
            CondField::Client => "SELECT name FROM clients WHERE id=?1",
            CondField::Category => "SELECT name FROM categories WHERE id=?1",
            CondField::Contact => "SELECT name FROM contacts WHERE id=?1",
            CondField::Priority => "SELECT name FROM ticket_priorities WHERE id=?1",
            CondField::Status | CondField::FromStatus => "SELECT name FROM ticket_statuses WHERE id=?1",
            _ => return None,
        };
        self.0.conn.query_row(sql, [id], |r| r.get(0)).ok()
    }
    fn priority_rank(&self, id: Id) -> Option<i64> {
        self.0.conn.query_row("SELECT position FROM ticket_priorities WHERE id=?1", [id], |r| r.get::<_, i64>(0)).ok().map(priority_rank)
    }
}

impl Desk {
    // ------------------------------------------------------------ rules

    /// Every rule in running order (position, then id), global and per board.
    pub fn automation_rules(&self) -> R<Vec<Rule>> {
        let mut st = self.conn.prepare("SELECT * FROM automation_rules ORDER BY position, id").map_err(e)?;
        let v = st.query_map([], rule_from_row).map_err(e)?.collect::<Result<Vec<_>, _>>().map_err(e)?;
        Ok(v)
    }

    pub fn automation_rule(&self, id: Id) -> R<Rule> {
        self.conn.query_row("SELECT * FROM automation_rules WHERE id=?1", [id], rule_from_row).optional().map_err(e)?.ok_or_else(|| "That rule does not exist.".into())
    }

    fn check_rule_refs(&self, r: &Rule) -> R<()> {
        if let Some(b) = r.board_id {
            self.board(b)?;
        }
        for a in &r.actions {
            match a {
                AutoAction::SetBoard(b) => {
                    self.board(b.trim().parse().unwrap_or(0)).map_err(|_| "A rule moves tickets to a board that does not exist.".to_string())?;
                }
                AutoAction::Assign(t) if !t.trim().is_empty() => {
                    if self.tech_name(t.trim().parse().ok()).is_none() {
                        return Err("A rule assigns to a person who does not exist.".into());
                    }
                }
                AutoAction::SendEmail(n) => {
                    self.custom_mail_template(n.trim().parse().unwrap_or(0)).map_err(|_| "A rule sends an email template that does not exist.".to_string())?;
                }
                AutoAction::SendCannedReply(c) => {
                    let id: Id = c.trim().parse().unwrap_or(0);
                    if !self.canned_responses()?.iter().any(|x| x.id == id && !x.retired) {
                        return Err("A rule sends a canned response that does not exist or is retired.".into());
                    }
                }
                AutoAction::AddCharge(v) => {
                    let (item, _) = parse_charge_value(v).ok_or("A rule adds a charge that is not valid.")?;
                    if self.charge_item(item).map(|i| i.retired).unwrap_or(true) {
                        return Err("A rule adds a charge item that does not exist or is retired.".into());
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }

    /// A new rule (`id` 0) or a changed one. New rules start switched off unless `enabled` is set.
    pub fn save_automation(&mut self, rule: &Rule, now: Ts) -> R<Id> {
        validate_rule(rule)?;
        let rule = &self.normalise_rule_refs(rule)?;
        self.check_rule_refs(rule)?;
        let (conditions, actions) = (serde_json::to_string(&rule.conditions).map_err(|x| x.to_string())?, serde_json::to_string(&rule.actions).map_err(|x| x.to_string())?);
        if rule.id == 0 {
            self.conn
                .execute(
                    "INSERT INTO automation_rules(name, enabled, trigger, board_id, position, stop_after, conditions, actions, created_at, updated_at) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?9)",
                    params![rule.name.trim(), rule.enabled, rule.trigger.key(), rule.board_id, rule.position, rule.stop_after, conditions, actions, now],
                )
                .map_err(e)?;
            return Ok(self.conn.last_insert_rowid());
        }
        self.automation_rule(rule.id)?;
        self.conn
            .execute(
                "UPDATE automation_rules SET name=?2, enabled=?3, trigger=?4, board_id=?5, position=?6, stop_after=?7, conditions=?8, actions=?9, updated_at=?10 WHERE id=?1",
                params![rule.id, rule.name.trim(), rule.enabled, rule.trigger.key(), rule.board_id, rule.position, rule.stop_after, conditions, actions, now],
            )
            .map_err(e)?;
        Ok(rule.id)
    }

    pub fn set_automation_enabled(&mut self, id: Id, enabled: bool, now: Ts) -> R<()> {
        self.automation_rule(id)?;
        self.conn.execute("UPDATE automation_rules SET enabled=?2, updated_at=?3 WHERE id=?1", params![id, enabled, now]).map_err(e)?;
        Ok(())
    }

    /// A rule goes; what it did stays in the log. Its schedule record goes with it.
    pub fn delete_automation(&mut self, id: Id) -> R<()> {
        self.automation_rule(id)?;
        self.conn.execute("DELETE FROM automation_schedule_runs WHERE rule_id=?1", [id]).map_err(e)?;
        self.conn.execute("DELETE FROM automation_rules WHERE id=?1", [id]).map_err(e)?;
        Ok(())
    }

    /// Moves a rule one place earlier or later in the running order: positions are renumbered
    /// 10, 20, 30... so the order is whole.
    pub fn move_automation(&mut self, id: Id, earlier: bool, now: Ts) -> R<()> {
        let rules = self.automation_rules()?;
        let i = rules.iter().position(|r| r.id == id).ok_or("That rule does not exist.")?;
        let j = if earlier { i.checked_sub(1) } else { (i + 1 < rules.len()).then_some(i + 1) };
        let Some(j) = j else { return Ok(()) };
        let mut order: Vec<Id> = rules.iter().map(|r| r.id).collect();
        order.swap(i, j);
        for (n, rid) in order.iter().enumerate() {
            self.conn.execute("UPDATE automation_rules SET position=?2, updated_at=?3 WHERE id=?1", params![rid, (n as i64 + 1) * 10, now]).map_err(e)?;
        }
        Ok(())
    }

    // ------------------------------------------------------------ events

    /// Queues an event for the rules, where a change is made. Nothing is queued when no switched-on
    /// rule listens to the trigger, and an event made by a rule's own action carries the rules that
    /// led to it. Never fails the change that caused it.
    pub(crate) fn auto_emit(&self, trigger: Trigger, ticket_id: Id, from_status: Option<Id>, now: Ts) {
        self.auto_emit_as(trigger, ticket_id, from_status, false, now)
    }

    fn auto_emit_as(&self, trigger: Trigger, ticket_id: Id, from_status: Option<Id>, caught_up: bool, now: Ts) {
        let listens: bool = self.conn.query_row("SELECT EXISTS (SELECT 1 FROM automation_rules WHERE enabled=1 AND trigger=?1)", [trigger.key()], |r| r.get(0)).unwrap_or(false);
        if !listens {
            return;
        }
        let chain = self.auto_chain.iter().map(|i| i.to_string()).collect::<Vec<_>>().join(",");
        let _ = self.conn.execute(
            "INSERT INTO automation_events(trigger, ticket_id, from_status, chain, created_at, caught_up) VALUES (?1,?2,?3,?4,?5,?6)",
            params![trigger.key(), ticket_id, from_status.map(|s| s.to_string()), chain, now, caught_up],
        );
    }

    /// How many events wait.
    pub fn automation_pending(&self) -> R<i64> {
        self.conn.query_row("SELECT COUNT(*) FROM automation_events WHERE processed_at IS NULL", [], |r| r.get(0)).map_err(e)
    }

    fn facts(&self, t: &Ticket, from: Option<Id>, now: Ts) -> R<Facts> {
        let zone = self.billing_zone()?;
        let (hour, weekday) = local_hour_weekday(&zone, now);
        Ok(Facts {
            board_id: t.board_id,
            client_id: t.client_id,
            priority_id: Some(t.priority_id),
            category_id: t.category_id,
            tags: self.tags_of(t.id)?,
            contact_id: t.contact_id,
            status_id: Some(t.status_id),
            from_status_id: from,
            title: t.title.clone(),
            hour,
            weekday,
            ..Facts::default()
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn auto_log(&self, now: Ts, rule: &Rule, ev: &LogCtx, outcome: &str, why: &str, done: &str) -> R<()> {
        self.conn
            .execute(
                "INSERT INTO automation_log(at, rule_id, rule_name, event_id, ticket_id, trigger, outcome, why, done, facts, caught_up) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11)",
                params![now, rule.id, rule.name, ev.event, ev.ticket, rule.trigger.key(), outcome, why, done, ev.facts, ev.caught_up],
            )
            .map_err(e)?;
        Ok(())
    }

    /// What an action does, in words (for the rules screen).
    pub fn action_sentence_for(&self, a: &AutoAction) -> String {
        self.action_sentence(a)
    }

    /// What one action would do or did, in a sentence.
    fn action_sentence(&self, a: &AutoAction) -> String {
        let v = a.value().trim();
        match a {
            AutoAction::SetPriority(_) => format!("set the priority to {}", priority_ref(v).and_then(|i| self.priority_def(i).ok()).map(|p| p.name).unwrap_or_else(|| v.to_string())),
            AutoAction::SetStatus(_) => format!("set the status to {}", status_ref(v).and_then(|i| self.status_def(i).ok()).map(|s| s.name).unwrap_or_else(|| v.to_string())),
            AutoAction::Assign(_) if v.is_empty() => "unassign it".into(),
            AutoAction::Assign(_) => format!("assign it to {}", self.tech_name(v.parse().ok()).unwrap_or_else(|| format!("#{v}"))),
            AutoAction::AddNote(_) => format!("add the internal note \"{v}\""),
            AutoAction::AddTag(_) => format!("add the tag {v}"),
            AutoAction::SetBoard(_) => format!("move it to the {} board", self.board(v.parse().unwrap_or(0)).map(|b| b.name).unwrap_or_else(|_| format!("#{v}"))),
            AutoAction::OpenLinkedTicket(_) => format!("open a linked ticket \"{v}\""),
            AutoAction::OpenClientTicket(_) => format!("open a ticket for the client \"{v}\""),
            AutoAction::SendEmail(_) => format!("send the email \"{}\" to the contact", self.custom_mail_template(v.parse().unwrap_or(0)).map(|t| t.0).unwrap_or_else(|_| format!("#{v}"))),
            AutoAction::SendCannedReply(_) => format!("send the canned reply \"{}\" to the contact", self.canned_responses().ok().and_then(|c| c.into_iter().find(|x| x.id.to_string() == v)).map(|c| c.name).unwrap_or_else(|| format!("#{v}"))),
            AutoAction::AddCharge(_) => match parse_charge_value(v) {
                Some((item, qty)) => {
                    let it = self.charge_item(item).ok();
                    let name = it.as_ref().map(|i| i.name.clone()).unwrap_or_else(|| format!("#{item}"));
                    let hourly = it.as_ref().is_some_and(|i| i.unit == ChargeUnit::Hour);
                    match (qty, hourly) {
                        (Some(m), true) => format!("add the charge {name} for {}", fmt_minutes(m)),
                        (Some(q), false) => format!("add the charge {name} \u{d7} {q}"),
                        (None, _) => format!("add the charge {name}"),
                    }
                }
                None => format!("add the charge {v}"),
            },
        }
    }

    /// Carries out one action on a ticket as the system. The ticket's own changes are ordinary
    /// ones (they show on its timeline and may queue events carrying the chain).
    fn run_action(&mut self, rule: &Rule, a: &AutoAction, ticket: Id, now: Ts) -> R<String> {
        let v = a.value().trim().to_string();
        match a {
            AutoAction::SetPriority(_) => {
                let p = priority_ref(&v).ok_or("not a priority")?;
                if self.ticket(ticket)?.priority_id != p {
                    self.set_priority(ticket, p, now)?;
                }
            }
            AutoAction::SetStatus(_) => {
                let s = status_ref(&v).ok_or("not a status")?;
                if self.ticket(ticket)?.status_id != s {
                    self.move_to_status(ticket, s, None, now)?;
                }
            }
            AutoAction::Assign(_) => {
                let who: Option<Id> = if v.is_empty() { None } else { Some(v.parse().map_err(|_| "not a person")?) };
                if self.ticket(ticket)?.assignee_id != who {
                    self.assign(ticket, who, now)?;
                }
            }
            AutoAction::AddNote(_) => self.add_note(ticket, None, &format!("Automation \"{}\": {v}", rule.name), true, now)?,
            AutoAction::AddTag(_) => {
                self.add_tag(ticket, &v, now)?;
            }
            AutoAction::SetBoard(_) => {
                let b: Id = v.parse().map_err(|_| "not a board")?;
                if self.ticket(ticket)?.board_id != b {
                    self.set_board(ticket, b, None, now)?;
                }
            }
            AutoAction::OpenClientTicket(_) => return Err("only a rule on an invoice can do this".into()),
            AutoAction::SendEmail(_) => return self.act_send_email(&v, Some(ticket), None, now),
            AutoAction::SendCannedReply(_) => return self.act_canned_reply(&v, ticket, now),
            AutoAction::AddCharge(_) => return self.act_add_charge(&v, Some(ticket), self.ticket(ticket)?.client_id, now),
            AutoAction::OpenLinkedTicket(_) => {
                let t = self.ticket(ticket)?;
                let nt = NewTicket { client_id: t.client_id, contact_id: t.contact_id, title: v.chars().take(200).collect(), priority_id: Some(t.priority_id).filter(|p| self.check_priority_usable(*p).is_ok()), assign: Assign::default(), description: format!("Opened by the automation \"{}\" for {}.", rule.name, self.reference(t.number)), board_id: Some(t.board_id), category_id: None };
                let child = self.create_ticket(&nt, None, now)?;
                // The new ticket waits on nothing; the old one is linked under it (#55) so it
                // can still be finished on its own.
                self.link_tickets(child, ticket, None, now)?;
            }
        }
        Ok(String::new())
    }

    /// The first contact of a client with an email address that looks right.
    fn contact_with_email(&self, client_id: Id, prefer: Option<Id>) -> R<Option<Contact>> {
        let all = self.contacts(client_id)?;
        let ok = |c: &Contact| validate_address(&c.email).is_ok();
        Ok(prefer.and_then(|p| all.iter().find(|c| c.id == p && ok(c)).cloned()).or_else(|| all.into_iter().find(ok)))
    }

    /// "Send email from a template": to the ticket's contact, or (an invoice rule) to the first
    /// contact of the invoice's client. Queued in the send log; the beat sends it.
    fn act_send_email(&mut self, v: &str, ticket: Option<Id>, invoice: Option<&InvoiceSummary>, now: Ts) -> R<String> {
        let n: Id = v.parse().map_err(|_| "not an email template")?;
        let (_, tpl) = self.custom_mail_template(n)?;
        let company = self.company()?.name;
        let mut f = CustomFacts { company, ..Default::default() };
        let (client_id, prefer) = match (ticket, invoice) {
            (Some(tid), _) => {
                let t = self.ticket(tid)?;
                f.reference = self.reference(t.number);
                f.title = t.title.clone();
                f.status = self.status_def(t.status_id).map(|s| s.name).unwrap_or_else(|_| t.status.label().into());
                f.priority = self.priority_def(t.priority_id).map(|p| p.name).unwrap_or_default();
                f.assignee = self.tech_name(t.assignee_id).unwrap_or_default();
                (t.client_id, t.contact_id)
            }
            (None, Some(inv)) => {
                f.number = inv.number.clone().unwrap_or_default();
                f.balance = fmt_money(inv.owed());
                let due = inv.due_on.as_deref().and_then(|d| parse_date(d).ok());
                f.due_date = due.map(fmt_date_short).unwrap_or_default();
                f.days_late = due.map(|d| days_late(d, self.today(now).unwrap_or(d)).to_string()).unwrap_or_default();
                (inv.client_id, None)
            }
            _ => return Err("there is nothing to send about".into()),
        };
        f.client = self.client(client_id)?.name;
        let contact = self.contact_with_email(client_id, prefer)?.ok_or("the client has no contact with an email address")?;
        f.contact = contact.name.clone();
        let out = render_mail(MailTemplateKind::Custom, &tpl, &custom_values(&f));
        self.queue_mail(&NewMail { kind: Some(MailKind::Automation), to: contact.email.clone(), subject: out.subject, body: out.body, ticket_id: ticket, invoice_id: invoice.map(|i| i.id), ..Default::default() }, None, now)?;
        let mut note = format!("queued for {}", contact.email);
        if !out.missing.is_empty() {
            note.push_str(&format!("; no value for {}", out.missing.iter().map(|m| format!("{{{m}}}")).collect::<Vec<_>>().join(", ")));
        }
        Ok(note)
    }

    /// "Send a canned reply": the canned text becomes a public update on the ticket and goes to
    /// the contact through the ticket reply template.
    fn act_canned_reply(&mut self, v: &str, ticket: Id, now: Ts) -> R<String> {
        let id: Id = v.parse().map_err(|_| "not a canned response")?;
        let canned = self.canned_responses()?.into_iter().find(|c| c.id == id && !c.retired).ok_or("the canned response does not exist or is retired")?;
        let t = self.ticket(ticket)?;
        let contact = self.contact_with_email(t.client_id, t.contact_id)?.ok_or("the ticket has no contact with an email address")?;
        let nu = NewUpdate { ticket_id: ticket, body: canned.body.clone(), kind: UpdateKind::Update, visibility: UpdateVisibility::Public, minutes: None, use_timer: false, work_type_id: None, billable: None, charge_item_id: None };
        self.post_update(&nu, None, now)?;
        let company = self.company()?.name;
        let tpl = self.mail_template(MailTemplateKind::Reply)?;
        let out = compose_reply(&tpl, &company, &self.reference(t.number), &t.title, &canned.body, "");
        self.queue_mail(&NewMail { kind: Some(MailKind::Automation), to: contact.email.clone(), subject: out.subject, body: out.body, ticket_id: Some(ticket), ..Default::default() }, None, now)?;
        Ok(format!("posted as a public update and queued for {}", contact.email))
    }

    /// "Add a charge": on the ticket, or on the client (an invoice rule).
    fn act_add_charge(&mut self, v: &str, ticket: Option<Id>, client_id: Id, now: Ts) -> R<String> {
        let (item_id, qty) = parse_charge_value(v).ok_or("not a charge")?;
        let item = self.charge_item(item_id)?;
        if item.retired {
            return Err("the charge item is retired".into());
        }
        let quantity = qty.unwrap_or(if item.unit == ChargeUnit::Hour { 60 } else { 1 });
        let c = NewCharge { ticket_id: ticket, client_id: if ticket.is_some() { None } else { Some(client_id) }, item_id, quantity: Some(quantity), description: String::new(), ..Default::default() };
        self.add_charge(&c, None, now)?;
        Ok(String::new())
    }

    /// Takes the queued events in order and runs the rules for each, writing the log. Each event
    /// is marked taken before its rules run, so it is processed once however it ends. Events the
    /// actions queue are taken in the same pass (up to a limit). Returns how many rules ran.
    pub fn process_automations(&mut self, now: Ts) -> R<usize> {
        let mut ran = 0;
        for _ in 0..PASS_LIMIT {
            let ev: Option<(Id, String, Id, Option<String>, String, bool)> = self
                .conn
                .query_row("SELECT id, trigger, ticket_id, from_status, chain, caught_up FROM automation_events WHERE processed_at IS NULL ORDER BY id LIMIT 1", [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)))
                .optional()
                .map_err(e)?;
            let Some((event_id, trig, ticket_id, from, chain, caught_up)) = ev else { break };
            self.conn.execute("UPDATE automation_events SET processed_at=?2 WHERE id=?1", params![event_id, now]).map_err(e)?;
            let Some(trigger) = Trigger::from_key(&trig) else { continue };
            let chain: Vec<Id> = chain.split(',').filter_map(|c| c.parse().ok()).collect();
            ran += self.run_rules_for(event_id, trigger, ticket_id, from.as_deref().and_then(status_ref), &chain, caught_up, now)?;
        }
        Ok(ran)
    }

    fn run_rules_for(&mut self, event_id: Id, trigger: Trigger, ticket_id: Id, from: Option<Id>, chain: &[Id], caught_up: bool, now: Ts) -> R<usize> {
        let rules = self.automation_rules()?;
        let mut ran = 0;
        let board = self.ticket(ticket_id)?.board_id;
        for rule in rules_in_order(&rules, board) {
            if !rule.enabled || rule.trigger != trigger {
                continue;
            }
            // The facts are read for every rule: an earlier rule's actions may have changed them.
            let t = self.ticket(ticket_id)?;
            let facts = self.facts(&t, from, now)?;
            // A catch-up runs after the rule's hour, so its hour conditions are not asked again.
            let asked;
            let rule_asked = if caught_up {
                asked = Rule { conditions: rule.conditions.iter().filter(|c| c.field != CondField::Hour).cloned().collect(), ..rule.clone() };
                &asked
            } else {
                rule
            };
            let mut ev = evaluate(rule_asked, trigger, &facts, chain, &Names(self));
            if caught_up && matches!(ev.outcome, Outcome::Fires | Outcome::NotMatched) {
                ev.why.insert(0, "caught up: the server was not running at this rule's hour, so it runs once now".into());
            }
            let lc = LogCtx { event: Some(event_id), ticket: Some(ticket_id), facts: facts_text(&facts, &Names(self)), caught_up };
            match ev.outcome {
                Outcome::NotForThis => {}
                Outcome::NotMatched => self.auto_log(now, rule, &lc, "no_match", &ev.why_text(), "")?,
                Outcome::Skipped => self.auto_log(now, rule, &lc, "skipped", &ev.why_text(), "")?,
                Outcome::Fires => {
                    let mut next = chain.to_vec();
                    next.push(rule.id);
                    let before = std::mem::replace(&mut self.auto_chain, next);
                    let mut done = vec![];
                    let mut failed = None;
                    for a in &rule.actions {
                        let s = self.action_sentence(a);
                        match self.run_action(rule, a, ticket_id, now) {
                            Ok(note) => done.push(if note.is_empty() { s } else { format!("{s} ({note})") }),
                            Err(why) => {
                                failed = Some(format!("could not {s}: {why}"));
                                break;
                            }
                        }
                    }
                    self.auto_chain = before;
                    let mut text = done.join("; ");
                    match failed {
                        None => self.auto_log(now, rule, &lc, "ran", &ev.why_text(), &text)?,
                        Some(why) => {
                            if !text.is_empty() {
                                text.push_str("; ");
                            }
                            text.push_str(&why);
                            self.auto_log(now, rule, &lc, "error", &ev.why_text(), &text)?;
                        }
                    }
                    ran += 1;
                    if rule.stop_after {
                        break;
                    }
                }
            }
        }
        Ok(ran)
    }

    /// The beat's part for daily rules: a switched-on `schedule` rule whose hour condition holds
    /// now, and that has not run today (in the company's time zone), queues one event for each
    /// open ticket, once. Returns how many events were queued.
    pub fn queue_scheduled_automations(&mut self, now: Ts) -> R<usize> {
        let today = date_text(self.today(now)?);
        let mut queued = 0;
        let rules: Vec<Rule> = self.automation_rules()?.into_iter().filter(|r| r.enabled && r.trigger == Trigger::Schedule).collect();
        for rule in rules {
            let zone = self.billing_zone()?;
            let (hour, weekday) = local_hour_weekday(&zone, now);
            // The time conditions decide whether it is the rule's time; the rest are the rule's
            // conditions on each ticket. A rule's hour that passed while the server was down is
            // run once on its return (#92), unless the rule was made or changed after that hour
            // began (then it was not owed today).
            let caught_up = match schedule_due(&rule.conditions, hour, weekday) {
                ScheduleDue::NotYet => continue,
                ScheduleDue::OnTime => false,
                ScheduleDue::CaughtUp { start } => {
                    let changed = self.rule_changed_at(rule.id)?;
                    let same_day = date_text(self.today(changed)?) == today;
                    if same_day && local_hour_weekday(&zone, changed).0 >= start {
                        continue;
                    }
                    true
                }
            };
            let fresh = self.conn.execute("INSERT OR IGNORE INTO automation_schedule_runs(rule_id, day) VALUES (?1,?2)", params![rule.id, today]).map_err(e)?;
            if fresh == 0 {
                continue;
            }
            let ids: Vec<Id> = {
                let mut st = self.conn.prepare("SELECT id FROM tickets WHERE status NOT IN ('resolved','closed') AND (?1 IS NULL OR board_id=?1) ORDER BY id").map_err(e)?;
                let v = st.query_map([rule.board_id], |r| r.get(0)).map_err(e)?.collect::<Result<Vec<_>, _>>().map_err(e)?;
                v
            };
            for id in ids {
                self.auto_emit_as(Trigger::Schedule, id, None, caught_up, now);
                queued += 1;
            }
        }
        Ok(queued)
    }

    fn rule_changed_at(&self, id: Id) -> R<Ts> {
        self.conn.query_row("SELECT updated_at FROM automation_rules WHERE id=?1", [id], |r| r.get(0)).map_err(e)
    }

    // ------------------------------------------------------------ retention (#92)

    /// How many days of the run log are kept (90 unless set).
    pub fn automation_keep_days(&self) -> R<i64> {
        self.conn.query_row("SELECT keep_days FROM automation_settings WHERE id=1", [], |r| r.get(0)).map_err(e)
    }

    pub fn set_automation_keep_days(&mut self, days: i64) -> R<()> {
        if !(30..=3650).contains(&days) {
            return Err("Keep the automation log for 30 to 3650 days.".into());
        }
        self.conn.execute("UPDATE automation_settings SET keep_days=?1 WHERE id=1", [days]).map_err(e)?;
        Ok(())
    }

    /// Deletes log lines older than the window; nothing else can delete one. Returns how many.
    pub fn prune_automation_log(&mut self, now: Ts) -> R<usize> {
        let cutoff = now - self.automation_keep_days()? * 86_400;
        self.conn.execute("UPDATE automation_settings SET prune_before=?1 WHERE id=1", [cutoff]).map_err(e)?;
        let n = self.conn.execute("DELETE FROM automation_log WHERE at < ?1", [cutoff]).map_err(e)?;
        // Close the door again: nothing is deletable between prunings.
        self.conn.execute("UPDATE automation_settings SET prune_before=0 WHERE id=1", []).map_err(e)?;
        Ok(n)
    }

    // ------------------------------------------------------------ invoice rules (#92)

    /// Runs the switched-on invoice rules for the overdue invoices: "becomes overdue" once per
    /// invoice, "reaches a reminder step" once per step of the reminder schedule (a backlog runs
    /// the latest step once and passes over the earlier ones, as the reminders do). A rule whose
    /// conditions do not hold leaves no line and is looked at again later (the amount owed or
    /// the days late may come to hold). Returns how many times rules ran.
    pub fn run_invoice_automations(&mut self, now: Ts) -> R<usize> {
        let rules: Vec<Rule> = self.automation_rules()?.into_iter().filter(|r| r.enabled && r.trigger.is_invoice()).collect();
        if rules.is_empty() {
            return Ok(0);
        }
        let today = self.today(now)?;
        let steps = self.reminder_settings()?.steps;
        let zone = self.billing_zone()?;
        let (hour, weekday) = local_hour_weekday(&zone, now);
        let mut ran = 0;
        for inv in self.overdue_invoices(None, now)? {
            let Some(due) = inv.due_on.as_deref().and_then(|d| parse_date(d).ok()) else { continue };
            let late = days_late(due, today);
            let facts = Facts { client_id: inv.client_id, owed_cents: inv.owed(), days_late: late, invoice: true, hour, weekday, ..Facts::default() };
            let number = inv.number.clone().unwrap_or_else(|| format!("#{}", inv.id));
            let line = format!("invoice {number}; client {}; {} owed; {late} {} late; due {}", inv.client, fmt_money(inv.owed()), if late == 1 { "day" } else { "days" }, fmt_date_short(due));
            for rule in &rules {
                let done: Vec<i64> = {
                    let mut st = self.conn.prepare("SELECT step_days FROM automation_invoice_runs WHERE rule_id=?1 AND invoice_id=?2").map_err(e)?;
                    let v = st.query_map(params![rule.id, inv.id], |r| r.get(0)).map_err(e)?.collect::<Result<Vec<i64>, _>>().map_err(e)?;
                    v
                };
                let (step, passed) = if rule.trigger == Trigger::InvoiceOverdue {
                    if done.contains(&0) {
                        continue;
                    }
                    (0, vec![])
                } else {
                    match reminder_due(&steps, late, &done) {
                        Some(x) => x,
                        None => continue,
                    }
                };
                let ev = evaluate(rule, rule.trigger, &facts, &[], &Names(self));
                if ev.outcome != Outcome::Fires {
                    continue;
                }
                // Marked before it runs: once however it ends.
                for st in passed.iter().chain(std::iter::once(&step)) {
                    self.conn.execute("INSERT OR IGNORE INTO automation_invoice_runs(rule_id, invoice_id, step_days, at) VALUES (?1,?2,?3,?4)", params![rule.id, inv.id, st, now]).map_err(e)?;
                }
                let lc = LogCtx { event: None, ticket: None, facts: line.clone(), caught_up: false };
                let before = std::mem::replace(&mut self.auto_chain, vec![rule.id]);
                let mut done_text = vec![];
                let mut failed = None;
                for a in &rule.actions {
                    let sentence = self.action_sentence(a);
                    let r = match a {
                        AutoAction::OpenClientTicket(title) => {
                            let nt = NewTicket {
                                client_id: inv.client_id,
                                contact_id: None,
                                title: title.trim().chars().take(200).collect(),
                                priority_id: Some(Priority::Normal.builtin_id()),
                                assign: Assign::default(),
                                description: format!("Opened by the automation \"{}\" for {line}.", rule.name),
                                board_id: None,
                                category_id: None,
                            };
                            self.create_ticket(&nt, None, now).map(|_| String::new())
                        }
                        AutoAction::SendEmail(v) => self.act_send_email(v.trim(), None, Some(&inv), now),
                        AutoAction::AddCharge(v) => self.act_add_charge(v.trim(), None, inv.client_id, now),
                        _ => Err("a rule on an invoice can only open a ticket for the client, send an email or add a charge".to_string()),
                    };
                    match r {
                        Ok(note) => done_text.push(if note.is_empty() { sentence } else { format!("{sentence} ({note})") }),
                        Err(why) => {
                            failed = Some(format!("could not {sentence}: {why}"));
                            break;
                        }
                    }
                }
                self.auto_chain = before;
                let mut text = done_text.join("; ");
                let outcome = match failed {
                    None => "ran",
                    Some(f) => {
                        if !text.is_empty() {
                            text.push_str("; ");
                        }
                        text.push_str(&f);
                        "error"
                    }
                };
                self.auto_log(now, rule, &lc, outcome, &ev.why_text(), &text)?;
                ran += 1;
            }
        }
        Ok(ran)
    }

    // ------------------------------------------------------------ the log and the dry run

    /// The log, newest first; one rule's or all.
    pub fn automation_log(&self, rule_id: Option<Id>, limit: i64) -> R<Vec<AutomationLogRow>> {
        let mut st = self
            .conn
            .prepare("SELECT id, at, rule_id, rule_name, ticket_id, trigger, outcome, why, done, facts, caught_up FROM automation_log WHERE (?1 IS NULL OR rule_id=?1) ORDER BY id DESC LIMIT ?2")
            .map_err(e)?;
        let v = st
            .query_map(params![rule_id, limit.clamp(1, 500)], |r| {
                Ok(AutomationLogRow { id: r.get(0)?, at: r.get(1)?, rule_id: r.get(2)?, rule_name: r.get(3)?, ticket_id: r.get(4)?, trigger: Trigger::from_key(&r.get::<_, String>(5)?).unwrap_or(Trigger::TicketCreated), outcome: r.get(6)?, why: r.get(7)?, done: r.get(8)?, facts: r.get(9)?, caught_up: r.get(10)? })
            })
            .map_err(e)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(e)?;
        Ok(v)
    }

    /// Tests a rule form (saved or not) against the 25 most recently changed tickets as if its
    /// trigger had just happened. Changes nothing and logs nothing; a switched-off rule is tried
    /// as if it were on.
    pub fn automation_dry_run(&self, rule: &Rule, now: Ts) -> R<Vec<DryRunRow>> {
        validate_rule(rule)?;
        if rule.trigger.is_invoice() {
            return Err("A dry run tries a rule on tickets. A rule on invoices runs when an invoice goes overdue or reaches a reminder step.".into());
        }
        let ids: Vec<Id> = {
            let mut st = self.conn.prepare("SELECT id FROM tickets ORDER BY updated_at DESC, id DESC LIMIT 25").map_err(e)?;
            let v = st.query_map([], |r| r.get(0)).map_err(e)?.collect::<Result<Vec<_>, _>>().map_err(e)?;
            v
        };
        let mut on = rule.clone();
        on.enabled = true;
        let mut out = vec![];
        for id in ids {
            let t = self.ticket(id)?;
            let from: Option<Id> = self
                .conn
                .query_row("SELECT from_status, from_status_id FROM status_changes WHERE ticket_id=?1 ORDER BY id DESC LIMIT 1", [id], |r| Ok((r.get::<_, String>(0)?, r.get::<_, Option<Id>>(1)?)))
                .optional()
                .map_err(e)?
                .and_then(|(k, i)| i.or_else(|| Status::from_key(&k).map(|s| s.builtin_id())));
            let facts = self.facts(&t, from, now)?;
            let ev = evaluate(&on, on.trigger, &facts, &[], &Names(self));
            let fires = ev.outcome == Outcome::Fires;
            out.push(DryRunRow { ticket_id: id, title: t.title.clone(), fires, why: ev.why_text(), would: if fires { on.actions.iter().map(|a| self.action_sentence(a)).collect() } else { vec![] } });
        }
        Ok(out)
    }
}

// The starting rules (#76): switched off, as examples. Boards by name where they exist.
pub(crate) fn seed_rules(d: &mut Desk, now: Ts) -> R<()> {
    let alerts: Option<Id> = d.conn.query_row("SELECT id FROM boards WHERE name='Alerts'", [], |r| r.get(0)).optional().map_err(e)?;
    let c = |field, op, value: &str| Condition { field, op, value: value.into() };
    let rules = vec![
        Rule {
            id: 0,
            name: "Raise tickets tagged vip to Urgent".into(),
            enabled: false,
            trigger: Trigger::TicketUpdated,
            board_id: None,
            position: 10,
            stop_after: false,
            conditions: vec![c(CondField::Tag, CondOp::Is, "vip"), c(CondField::Priority, CondOp::IsNot, "urgent")],
            actions: vec![AutoAction::SetPriority("urgent".into()), AutoAction::AddNote("A vip ticket: raised to Urgent.".into())],
        },
        Rule {
            id: 0,
            name: "Tag new alerts as automatic".into(),
            enabled: false,
            trigger: Trigger::AssetAlert,
            board_id: alerts,
            position: 20,
            stop_after: false,
            conditions: vec![],
            actions: vec![AutoAction::AddTag("automatic".into())],
        },
        Rule {
            id: 0,
            name: "Reopen when the client replies after Resolved".into(),
            enabled: false,
            trigger: Trigger::ReplyReceived,
            board_id: None,
            position: 30,
            stop_after: false,
            conditions: vec![c(CondField::Status, CondOp::Is, "resolved")],
            actions: vec![AutoAction::SetStatus("open".into()), AutoAction::AddNote("The client replied after Resolved: reopened.".into())],
        },
        Rule {
            id: 0,
            name: "Note when an Urgent ticket's SLA is at risk".into(),
            enabled: false,
            trigger: Trigger::SlaAtRisk,
            board_id: None,
            position: 40,
            stop_after: false,
            conditions: vec![c(CondField::Priority, CondOp::AtLeast, "high")],
            actions: vec![AutoAction::AddNote("The SLA is at risk: look at this now.".into()), AutoAction::AddTag("sla-risk".into())],
        },
        Rule {
            id: 0,
            name: "After-hours tickets get a tag".into(),
            enabled: false,
            trigger: Trigger::TicketCreated,
            board_id: None,
            position: 50,
            stop_after: false,
            conditions: vec![c(CondField::Hour, CondOp::Between, "18-8")],
            actions: vec![AutoAction::AddTag("after-hours".into())],
        },
    ];
    for r in rules {
        d.save_automation(&r, now)?;
    }
    Ok(())
}
