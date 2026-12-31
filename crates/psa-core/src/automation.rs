//! Automations (#76): the pure rule evaluator. No storage and no clock: a rule, an event and the
//! facts about the ticket go in, and what held, what did not and why comes out. The engine that
//! queues events and carries out actions lives in psa-store (`automation.rs`) and the server.

use crate::{fmt_money, parse_money, Cents, Id, Priority, Status};
use serde::{Deserialize, Serialize};

/// The longest chain of rules causing events that cause rules (#76 loop protection).
pub const MAX_CHAIN_DEPTH: u32 = 5;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Trigger {
    TicketCreated,
    /// Priority, board or assignee changed.
    TicketUpdated,
    StatusChanged,
    /// A client's reply arrived (typed in or by email).
    ReplyReceived,
    /// A connector's alert opened a ticket.
    AssetAlert,
    /// An SLA escalation step was reached (#30).
    SlaAtRisk,
    /// Once a day at a set local time; the rule's hour window says when.
    Schedule,
    /// An invoice became overdue, once per invoice (#92). Works on invoices, not tickets.
    InvoiceOverdue,
    /// An overdue invoice reached a step of the payment reminder schedule (#57), once per step.
    InvoiceReminderStep,
}

impl Trigger {
    pub const ALL: [Trigger; 9] = [Trigger::TicketCreated, Trigger::TicketUpdated, Trigger::StatusChanged, Trigger::ReplyReceived, Trigger::AssetAlert, Trigger::SlaAtRisk, Trigger::Schedule, Trigger::InvoiceOverdue, Trigger::InvoiceReminderStep];
    /// Whether the rule's subject is an invoice.
    pub fn is_invoice(self) -> bool {
        matches!(self, Trigger::InvoiceOverdue | Trigger::InvoiceReminderStep)
    }
    pub fn key(self) -> &'static str {
        match self {
            Trigger::TicketCreated => "ticket_created",
            Trigger::TicketUpdated => "ticket_updated",
            Trigger::StatusChanged => "status_changed",
            Trigger::ReplyReceived => "reply_received",
            Trigger::AssetAlert => "asset_alert",
            Trigger::SlaAtRisk => "sla_at_risk",
            Trigger::Schedule => "schedule",
            Trigger::InvoiceOverdue => "invoice_overdue",
            Trigger::InvoiceReminderStep => "invoice_reminder_step",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Trigger::TicketCreated => "A ticket is created",
            Trigger::TicketUpdated => "A ticket's priority, board or assignee changes",
            Trigger::StatusChanged => "A ticket's status changes",
            Trigger::ReplyReceived => "A client replies",
            Trigger::AssetAlert => "An alert opens a ticket",
            Trigger::SlaAtRisk => "A ticket's SLA is at risk",
            Trigger::Schedule => "Every day, for open tickets",
            Trigger::InvoiceOverdue => "An invoice becomes overdue",
            Trigger::InvoiceReminderStep => "An overdue invoice reaches a reminder step",
        }
    }
    pub fn from_key(k: &str) -> Option<Trigger> {
        Trigger::ALL.into_iter().find(|t| t.key() == k)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CondField {
    Board,
    Client,
    Priority,
    Category,
    Tag,
    Contact,
    Status,
    /// The status a status change came from.
    FromStatus,
    TitleContains,
    /// Local hour of the day, 0 to 23.
    Hour,
    /// Local weekday, 1 (Monday) to 7 (Sunday).
    Weekday,
    /// An invoice's amount still owed, in currency units (invoice rules).
    Amount,
    /// Days an invoice is past its due date (invoice rules).
    DaysLate,
}

impl CondField {
    pub const ALL: [CondField; 13] = [
        CondField::Board,
        CondField::Client,
        CondField::Priority,
        CondField::Category,
        CondField::Tag,
        CondField::Contact,
        CondField::Status,
        CondField::FromStatus,
        CondField::TitleContains,
        CondField::Hour,
        CondField::Weekday,
        CondField::Amount,
        CondField::DaysLate,
    ];
    pub fn label(self) -> &'static str {
        match self {
            CondField::Board => "Board",
            CondField::Client => "Client",
            CondField::Priority => "Priority",
            CondField::Category => "Category",
            CondField::Tag => "Tag",
            CondField::Contact => "Contact",
            CondField::Status => "Status",
            CondField::FromStatus => "Status it came from",
            CondField::TitleContains => "Title",
            CondField::Hour => "Hour of the day",
            CondField::Weekday => "Weekday",
            CondField::Amount => "Amount owed",
            CondField::DaysLate => "Days late",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CondOp {
    Is,
    IsNot,
    /// Text contains (title, tag).
    Contains,
    /// Priority at least, hour and weekday not before.
    AtLeast,
    /// Hour from-to ("18-8" wraps past midnight), weekday from-to.
    Between,
}

impl CondOp {
    pub fn label(self) -> &'static str {
        match self {
            CondOp::Is => "is",
            CondOp::IsNot => "is not",
            CondOp::Contains => "contains",
            CondOp::AtLeast => "is at least",
            CondOp::Between => "is between",
        }
    }
}

/// One condition: `field op value`. Ids and keys are text so a rule is one plain JSON value.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Condition {
    pub field: CondField,
    pub op: CondOp,
    pub value: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum AutoAction {
    SetPriority(String),
    SetStatus(String),
    /// A tech's id as text; "" unassigns.
    Assign(String),
    /// An internal note.
    AddNote(String),
    AddTag(String),
    SetBoard(String),
    /// A new ticket for the same client, titled so.
    OpenLinkedTicket(String),
    /// A new ticket for the invoice's client, titled so (invoice rules only).
    OpenClientTicket(String),
    /// Send an email from the company's own template (its number as text) to the ticket's
    /// contact, or to the invoice's client (#78).
    SendEmail(String),
    /// Post a canned response (its id as text) as a public reply on the ticket and email it to
    /// the contact (#78).
    SendCannedReply(String),
    /// A charge: "<charge item id>" or "<charge item id>:<quantity>" (minutes for an hourly item,
    /// units for the rest; none: 60 minutes or 1 unit), on the ticket or the invoice's client (#78).
    AddCharge(String),
}

/// A charge action's value read: the charge item and the quantity, if given.
pub fn parse_charge_value(v: &str) -> Option<(Id, Option<i64>)> {
    let (item, qty) = match v.trim().split_once(':') {
        Some((i, q)) => (i, Some(q)),
        None => (v.trim(), None),
    };
    let item: Id = item.trim().parse().ok().filter(|i| *i > 0)?;
    let qty = match qty {
        Some(q) => Some(q.trim().parse::<i64>().ok().filter(|q| (1..=100_000).contains(q))?),
        None => None,
    };
    Some((item, qty))
}

impl AutoAction {
    pub fn label(&self) -> &'static str {
        match self {
            AutoAction::SetPriority(_) => "Set the priority",
            AutoAction::SetStatus(_) => "Set the status",
            AutoAction::Assign(_) => "Assign to",
            AutoAction::AddNote(_) => "Add an internal note",
            AutoAction::AddTag(_) => "Add the tag",
            AutoAction::SetBoard(_) => "Move to the board",
            AutoAction::OpenLinkedTicket(_) => "Open a linked ticket",
            AutoAction::OpenClientTicket(_) => "Open a ticket for the client",
            AutoAction::SendEmail(_) => "Send email from a template",
            AutoAction::SendCannedReply(_) => "Send a canned reply",
            AutoAction::AddCharge(_) => "Add a charge",
        }
    }
    pub fn value(&self) -> &str {
        match self {
            AutoAction::SetPriority(v) | AutoAction::SetStatus(v) | AutoAction::Assign(v) | AutoAction::AddNote(v) | AutoAction::AddTag(v) | AutoAction::SetBoard(v) | AutoAction::OpenLinkedTicket(v) | AutoAction::OpenClientTicket(v) | AutoAction::SendEmail(v) | AutoAction::SendCannedReply(v) | AutoAction::AddCharge(v) => v,
        }
    }
}

/// A rule as kept.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rule {
    pub id: Id,
    pub name: String,
    pub enabled: bool,
    pub trigger: Trigger,
    /// None: every board.
    pub board_id: Option<Id>,
    /// Lower runs first; ties by id.
    pub position: i64,
    /// Stop with the later rules once this one ran.
    pub stop_after: bool,
    pub conditions: Vec<Condition>,
    pub actions: Vec<AutoAction>,
}

/// The facts about one ticket at one moment (what conditions look at).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Facts {
    pub board_id: Id,
    pub client_id: Id,
    /// Priority and status rows (#77).
    pub priority_id: Option<Id>,
    pub category_id: Option<Id>,
    pub tags: Vec<String>,
    pub contact_id: Option<Id>,
    pub status_id: Option<Id>,
    pub from_status_id: Option<Id>,
    pub title: String,
    /// Local hour 0 to 23 and weekday 1 (Monday) to 7.
    pub hour: u32,
    pub weekday: u32,
    /// An invoice rule's facts (#92): the amount still owed in cents, the days past due, and the
    /// flag that says the subject is an invoice, not a ticket.
    pub owed_cents: Cents,
    pub days_late: i64,
    pub invoice: bool,
}

/// What one condition said.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Verdict {
    pub held: bool,
    pub text: String,
}

/// Why a rule did or did not run for an event.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    /// Every condition held: the actions run.
    Fires,
    /// The rule is for another trigger or board: not worth a log line.
    NotForThis,
    /// A condition did not hold.
    NotMatched,
    /// Not run: switched off, or loop protection.
    Skipped,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Evaluation {
    pub outcome: Outcome,
    /// The sentences, one per condition checked (or the one skip reason).
    pub why: Vec<String>,
}

impl Evaluation {
    pub fn why_text(&self) -> String {
        self.why.join("; ")
    }
}

fn parse_id(v: &str) -> Option<Id> {
    v.trim().parse().ok()
}

/// Names the screens know ids by (boards, clients, tags...), so sentences say names. The engine
/// passes what it has; with none the ids are shown.
pub trait Names {
    fn name(&self, field: CondField, id: Id) -> Option<String>;
    /// How urgent a priority row is: higher is more urgent. None falls back to the built-in order.
    fn priority_rank(&self, _id: Id) -> Option<i64> {
        None
    }
}

/// A priority a rule names: a row id, or one of the old keys (low, normal, high, urgent) that
/// rules written before #77 hold.
pub fn priority_ref(v: &str) -> Option<Id> {
    let v = v.trim();
    v.parse::<Id>().ok().filter(|i| *i > 0).or_else(|| Priority::from_key(v).map(|p| p.builtin_id()))
}

/// A status a rule names: a row id, or one of the old keys.
pub fn status_ref(v: &str) -> Option<Id> {
    let v = v.trim();
    v.parse::<Id>().ok().filter(|i| *i > 0).or_else(|| Status::from_key(v).map(|s| s.builtin_id()))
}

fn priority_name(names: &dyn Names, id: Id) -> String {
    names.name(CondField::Priority, id).or_else(|| Priority::from_builtin_id(id).map(|p| p.label().to_string())).unwrap_or_else(|| format!("#{id}"))
}

fn status_name(names: &dyn Names, f: CondField, id: Id) -> String {
    names.name(f, id).or_else(|| Status::from_builtin_id(id).map(|s| s.label().to_string())).unwrap_or_else(|| format!("#{id}"))
}

fn rank_of(names: &dyn Names, id: Id) -> Option<i64> {
    names.priority_rank(id).or_else(|| Priority::from_builtin_id(id).map(|p| p.rank()))
}

pub struct NoNames;
impl Names for NoNames {
    fn name(&self, _: CondField, _: Id) -> Option<String> {
        None
    }
}

fn shown(names: &dyn Names, f: CondField, v: &str) -> String {
    match (f, parse_id(v)) {
        (CondField::Board | CondField::Client | CondField::Category | CondField::Contact, Some(id)) => names.name(f, id).unwrap_or_else(|| format!("#{id}")),
        (CondField::Priority, _) => priority_ref(v).map(|id| priority_name(names, id)).unwrap_or_else(|| v.to_string()),
        (CondField::Status | CondField::FromStatus, _) => status_ref(v).map(|id| status_name(names, f, id)).unwrap_or_else(|| v.to_string()),
        _ => v.trim().to_string(),
    }
}

/// Whether `h` lies in the hour window "from-to" (inclusive of from, exclusive of to; "18-8" wraps).
fn in_window(h: u32, value: &str, max: u32, min: u32) -> Option<bool> {
    let (a, b) = value.split_once('-')?;
    let (a, b): (u32, u32) = (a.trim().parse().ok()?, b.trim().parse().ok()?);
    if a < min || a > max || b < min || b > max {
        return None;
    }
    // Weekdays are inclusive both ends (Mon-Fri); hours are from (inclusive) to (exclusive).
    let inclusive = min == 1;
    Some(if a <= b {
        if inclusive { h >= a && h <= b } else { h >= a && h < b }
    } else if inclusive {
        h >= a || h <= b
    } else {
        h >= a || h < b
    })
}

/// One condition against the facts: whether it holds and a sentence saying why.
pub fn check_condition(c: &Condition, f: &Facts, names: &dyn Names) -> Verdict {
    use CondField as F;
    use CondOp as O;
    let want = shown(names, c.field, &c.value);
    let label = c.field.label();
    let (held, have): (bool, String) = match (c.field, c.op) {
        (F::Board, O::Is | O::IsNot) => (parse_id(&c.value) == Some(f.board_id), shown(names, F::Board, &f.board_id.to_string())),
        (F::Client, O::Is | O::IsNot) => (parse_id(&c.value) == Some(f.client_id), shown(names, F::Client, &f.client_id.to_string())),
        (F::Category, O::Is | O::IsNot) => (parse_id(&c.value) == f.category_id && f.category_id.is_some(), f.category_id.map(|i| shown(names, F::Category, &i.to_string())).unwrap_or_else(|| "none".into())),
        (F::Contact, O::Is | O::IsNot) => (parse_id(&c.value) == f.contact_id && f.contact_id.is_some(), f.contact_id.map(|i| shown(names, F::Contact, &i.to_string())).unwrap_or_else(|| "none".into())),
        (F::Priority, O::Is | O::IsNot) => (priority_ref(&c.value) == f.priority_id && f.priority_id.is_some(), f.priority_id.map(|p| priority_name(names, p)).unwrap_or_default()),
        (F::Priority, O::AtLeast) => {
            let ok = match (priority_ref(&c.value).and_then(|w| rank_of(names, w)), f.priority_id.and_then(|p| rank_of(names, p))) {
                (Some(w), Some(p)) => p >= w,
                _ => false,
            };
            (ok, f.priority_id.map(|p| priority_name(names, p)).unwrap_or_default())
        }
        (F::Status, O::Is | O::IsNot) => (status_ref(&c.value) == f.status_id && f.status_id.is_some(), f.status_id.map(|s| status_name(names, F::Status, s)).unwrap_or_default()),
        (F::FromStatus, O::Is | O::IsNot) => (status_ref(&c.value) == f.from_status_id && f.from_status_id.is_some(), f.from_status_id.map(|s| status_name(names, F::FromStatus, s)).unwrap_or_else(|| "none".into())),
        (F::Tag, O::Is | O::IsNot) => (f.tags.iter().any(|t| t.eq_ignore_ascii_case(c.value.trim())), if f.tags.is_empty() { "no tags".into() } else { f.tags.join(", ") }),
        (F::Tag, O::Contains) => (f.tags.iter().any(|t| t.to_lowercase().contains(&c.value.trim().to_lowercase())), if f.tags.is_empty() { "no tags".into() } else { f.tags.join(", ") }),
        (F::TitleContains, O::Contains | O::Is | O::IsNot) => (f.title.to_lowercase().contains(&c.value.trim().to_lowercase()) && !c.value.trim().is_empty(), format!("\"{}\"", f.title)),
        (F::Hour, O::Between) => match in_window(f.hour, &c.value, 23, 0) {
            Some(b) => (b, format!("{}:00", f.hour)),
            None => return Verdict { held: false, text: format!("{label} {} \"{}\": not a window such as 8-18; no.", c.op.label(), c.value) },
        },
        (F::Hour, O::Is | O::IsNot) => (parse_id(&c.value) == Some(f.hour as Id), format!("{}:00", f.hour)),
        (F::Hour, O::AtLeast) => (parse_id(&c.value).is_some_and(|h| f.hour as Id >= h), format!("{}:00", f.hour)),
        (F::Weekday, O::Between) => match in_window(f.weekday, &c.value, 7, 1) {
            Some(b) => (b, weekday_name(f.weekday).into()),
            None => return Verdict { held: false, text: format!("{label} {} \"{}\": not a window such as 1-5; no.", c.op.label(), c.value) },
        },
        (F::Amount, O::AtLeast | O::Is | O::IsNot) => match parse_money(&c.value) {
            Ok(want) => (if c.op == O::AtLeast { f.owed_cents >= want } else { f.owed_cents == want }, fmt_money(f.owed_cents)),
            Err(_) => return Verdict { held: false, text: format!("{label} {} \"{}\": not an amount such as 500 or 1200.50; no.", c.op.label(), c.value) },
        },
        (F::DaysLate, O::AtLeast | O::Is | O::IsNot) => (parse_id(&c.value).is_some_and(|d| if c.op == O::AtLeast { f.days_late >= d } else { f.days_late == d }), f.days_late.to_string()),
        (F::Weekday, O::Is | O::IsNot) => (parse_id(&c.value) == Some(f.weekday as Id), weekday_name(f.weekday).into()),
        _ => return Verdict { held: false, text: format!("{label} {} {want}: that comparison does not exist for {label}; no.", c.op.label()) },
    };
    let held = if c.op == CondOp::IsNot { !held } else { held };
    let subject = if f.invoice { "invoice" } else { "ticket" };
    let want_text = if matches!((c.field, c.op), (F::Hour, O::Between) | (F::Weekday, O::Between)) { c.value.trim().to_string() } else { want };
    Verdict { held, text: format!("{label} {} {want_text}, {subject} has {have}: {}", c.op.label(), if held { "yes" } else { "no" }) }
}

fn weekday_name(d: u32) -> &'static str {
    ["", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"].get(d as usize).copied().unwrap_or("?")
}

/// Loop protection (#76): a rule already in the chain that led to this event would run itself,
/// and a chain deeper than `MAX_CHAIN_DEPTH` stops. Returns the reason to skip.
pub fn loop_guard(rule_id: Id, chain: &[Id]) -> Option<String> {
    if chain.contains(&rule_id) {
        return Some("would run itself: this rule's own action caused this event".into());
    }
    if chain.len() as u32 >= MAX_CHAIN_DEPTH {
        return Some(format!("chain too deep: {} rules already led here (the most is {MAX_CHAIN_DEPTH})", chain.len()));
    }
    None
}

/// Whether a rule fires for an event: its trigger and board first (a rule for something else is
/// `NotForThis`), then loop protection and the switch, then every condition (all are checked and
/// reported, so the log says everything that was wrong).
pub fn evaluate(rule: &Rule, trigger: Trigger, facts: &Facts, chain: &[Id], names: &dyn Names) -> Evaluation {
    if rule.trigger != trigger || rule.board_id.is_some_and(|b| b != facts.board_id) {
        return Evaluation { outcome: Outcome::NotForThis, why: vec![] };
    }
    if let Some(why) = loop_guard(rule.id, chain) {
        return Evaluation { outcome: Outcome::Skipped, why: vec![why] };
    }
    if !rule.enabled {
        return Evaluation { outcome: Outcome::Skipped, why: vec!["the rule is switched off".into()] };
    }
    let verdicts: Vec<Verdict> = rule.conditions.iter().map(|c| check_condition(c, facts, names)).collect();
    let all = verdicts.iter().all(|v| v.held);
    let mut why: Vec<String> = verdicts.into_iter().map(|v| v.text).collect();
    if why.is_empty() {
        why.push("no conditions: every such event".into());
    }
    Evaluation { outcome: if all { Outcome::Fires } else { Outcome::NotMatched }, why }
}

/// The rules for an event in the order they run: the ticket's board's and the global ones, by
/// position then id, up to and including the first that fires with "stop after". Returns the
/// ids in order of consideration with each evaluation, leaving the stop to the caller's loop.
pub fn rules_in_order(rules: &[Rule], board_id: Id) -> Vec<&Rule> {
    let mut v: Vec<&Rule> = rules.iter().filter(|r| r.board_id.is_none() || r.board_id == Some(board_id)).collect();
    v.sort_by_key(|r| (r.position, r.id));
    v
}

/// The local hour (0 to 23) and weekday (1 Monday to 7 Sunday) of `ts` in the time zone `tz`
/// (UTC when the zone is unknown).
pub fn local_hour_weekday(tz: &str, ts: i64) -> (u32, u32) {
    use chrono::{Datelike, Timelike};
    let utc = chrono::DateTime::from_timestamp(ts, 0).unwrap_or_default();
    match tz.parse::<chrono_tz::Tz>() {
        Ok(z) => {
            let l = utc.with_timezone(&z);
            (l.hour(), l.weekday().number_from_monday())
        }
        Err(_) => (utc.hour(), utc.weekday().number_from_monday()),
    }
}

/// "2026-12-14 05:38" in the zone (UTC when unknown).
pub fn fmt_local_datetime(tz: &str, ts: i64) -> String {
    let utc = chrono::DateTime::from_timestamp(ts, 0).unwrap_or_default();
    match tz.parse::<chrono_tz::Tz>() {
        Ok(z) => utc.with_timezone(&z).format("%Y-%m-%d %H:%M").to_string(),
        Err(_) => utc.format("%Y-%m-%d %H:%M").to_string(),
    }
}

/// Where a daily rule stands against its hour conditions right now (#92).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScheduleDue {
    /// The hour conditions hold now: run.
    OnTime,
    /// Every hour condition holds or its window already passed today (the server was not
    /// running then): run once now. `start` is the local hour the latest passed window began.
    CaughtUp { start: u32 },
    /// Not today yet (a window is still to come, or a weekday condition does not hold).
    NotYet,
}

/// Whether a schedule rule is due at local `hour` on `weekday`, looking only at its hour and
/// weekday conditions. A window that passed today counts as due once, so a server that was down
/// at the rule's hour still runs it when it comes back; whether the rule existed at that hour is
/// the caller's business.
pub fn schedule_due(conditions: &[Condition], hour: u32, weekday: u32) -> ScheduleDue {
    let facts = Facts { hour, weekday, ..Facts::default() };
    if !conditions.iter().filter(|c| c.field == CondField::Weekday).all(|c| check_condition(c, &facts, &NoNames).held) {
        return ScheduleDue::NotYet;
    }
    let mut passed: Option<u32> = None;
    for c in conditions.iter().filter(|c| c.field == CondField::Hour) {
        if check_condition(c, &facts, &NoNames).held {
            continue;
        }
        let v = c.value.trim();
        // (the local hour the window began, whether it is over at `hour`)
        let over = match c.op {
            CondOp::Is => parse_id(v).filter(|h| (0..24).contains(h)).map(|h| (h as u32, hour as i64 > h)),
            CondOp::Between => v
                .split_once('-')
                .and_then(|(a, b)| Some((a.trim().parse::<u32>().ok()?, b.trim().parse::<u32>().ok()?)))
                .filter(|(a, b)| *a < 24 && *b < 24 && a != b)
                .map(|(a, b)| if a < b { (a, hour >= b) } else { (0, hour >= b) }),
            _ => None,
        };
        match over {
            Some((start, true)) => passed = Some(passed.map_or(start, |p| p.max(start))),
            _ => return ScheduleDue::NotYet,
        }
    }
    match passed {
        None => ScheduleDue::OnTime,
        Some(start) => ScheduleDue::CaughtUp { start },
    }
}

/// The ticket values the conditions were checked against, in one line, for the run log (#92).
pub fn facts_text(f: &Facts, names: &dyn Names) -> String {
    let one = |field: CondField, id: Id| names.name(field, id).unwrap_or_else(|| format!("#{id}"));
    let mut v = vec![format!("board {}", one(CondField::Board, f.board_id)), format!("client {}", one(CondField::Client, f.client_id))];
    if let Some(p) = f.priority_id {
        v.push(format!("priority {}", priority_name(names, p)));
    }
    if let Some(s) = f.status_id {
        v.push(format!("status {}", status_name(names, CondField::Status, s)));
    }
    if let Some(s) = f.from_status_id {
        v.push(format!("came from {}", status_name(names, CondField::FromStatus, s)));
    }
    if let Some(c) = f.category_id {
        v.push(format!("category {}", one(CondField::Category, c)));
    }
    if let Some(c) = f.contact_id {
        v.push(format!("contact {}", one(CondField::Contact, c)));
    }
    v.push(if f.tags.is_empty() { "no tags".into() } else { format!("tags {}", f.tags.join(", ")) });
    v.push(format!("title \"{}\"", f.title));
    v.push(format!("{}:00 {}", f.hour, weekday_name(f.weekday)));
    v.join("; ")
}

/// Whether a rule's own form is acceptable: a name, at least one action, valid values.
pub fn validate_rule(r: &Rule) -> Result<(), String> {
    if r.name.trim().is_empty() {
        return Err("Give the rule a name.".into());
    }
    if r.name.trim().chars().count() > 80 {
        return Err("The rule's name is at most 80 characters.".into());
    }
    if r.actions.is_empty() {
        return Err("A rule needs at least one action.".into());
    }
    if r.conditions.len() > 12 || r.actions.len() > 12 {
        return Err("A rule has at most 12 conditions and 12 actions.".into());
    }
    for a in &r.actions {
        let v = a.value().trim();
        let bad = match a {
            AutoAction::SetPriority(_) => priority_ref(v).is_none().then_some("a priority"),
            AutoAction::SetStatus(_) => status_ref(v).is_none().then_some("a status"),
            AutoAction::Assign(_) => (!v.is_empty() && parse_id(v).is_none()).then_some("a person"),
            AutoAction::SetBoard(_) => parse_id(v).is_none().then_some("a board"),
            AutoAction::AddNote(_) | AutoAction::AddTag(_) | AutoAction::OpenLinkedTicket(_) | AutoAction::OpenClientTicket(_) => v.is_empty().then_some("some text"),
            AutoAction::SendEmail(_) => parse_id(v).is_none().then_some("an email template"),
            AutoAction::SendCannedReply(_) => parse_id(v).is_none().then_some("a canned response"),
            AutoAction::AddCharge(_) => parse_charge_value(v).is_none().then_some("a charge item (and a quantity of 1 or more)"),
        };
        if let Some(what) = bad {
            return Err(format!("\"{}\" needs {what}.", a.label()));
        }
        if v.chars().count() > 2000 {
            return Err(format!("\"{}\" is too long.", a.label()));
        }
    }
    if r.trigger.is_invoice() {
        if r.board_id.is_some() {
            return Err("An invoice belongs to no board: leave the board as every board.".into());
        }
        if let Some(a) = r.actions.iter().find(|a| !matches!(a, AutoAction::OpenClientTicket(_) | AutoAction::SendEmail(_) | AutoAction::AddCharge(_))) {
            return Err(format!("\"{}\" is for tickets; a rule on an invoice can open a ticket for the client, send an email from a template or add a charge.", a.label()));
        }
        if let Some(c) = r.conditions.iter().find(|c| !matches!(c.field, CondField::Client | CondField::Amount | CondField::DaysLate)) {
            return Err(format!("{} is a ticket's; a rule on an invoice looks at the client, the amount owed and the days late.", c.field.label()));
        }
    } else {
        if let Some(c) = r.conditions.iter().find(|c| matches!(c.field, CondField::Amount | CondField::DaysLate)) {
            return Err(format!("{} is an invoice's; it belongs in a rule on an invoice.", c.field.label()));
        }
        if r.actions.iter().any(|a| matches!(a, AutoAction::OpenClientTicket(_))) {
            return Err("\"Open a ticket for the client\" is for rules on invoices; a ticket rule can open a linked ticket.".into());
        }
    }
    for c in &r.conditions {
        let v = c.value.trim();
        if v.is_empty() {
            return Err(format!("The condition on {} needs a value.", c.field.label().to_lowercase()));
        }
        // A condition that cannot work is refused when saved, not found out in the log.
        let probe = check_condition(c, &Facts::default(), &NoNames);
        if probe.text.contains("does not exist") || probe.text.contains("not a window") || probe.text.contains("not an amount") {
            return Err(probe.text);
        }
    }
    if r.trigger == Trigger::Schedule && !r.conditions.iter().any(|c| c.field == CondField::Hour) {
        return Err("A schedule rule needs an \"Hour of the day\" condition saying when it runs.".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts() -> Facts {
        Facts { board_id: 1, client_id: 7, priority_id: Some(Priority::High.builtin_id()), category_id: Some(3), tags: vec!["vip".into(), "Printer".into()], contact_id: Some(9), status_id: Some(Status::Open.builtin_id()), from_status_id: Some(Status::New.builtin_id()), title: "Printer jams on tray 2".into(), hour: 20, weekday: 6, ..Facts::default() }
    }
    fn c(field: CondField, op: CondOp, v: &str) -> Condition {
        Condition { field, op, value: v.into() }
    }
    fn held(cond: Condition) -> bool {
        check_condition(&cond, &facts(), &NoNames).held
    }
    fn rule(trigger: Trigger, conditions: Vec<Condition>) -> Rule {
        Rule { id: 1, name: "R".into(), enabled: true, trigger, board_id: None, position: 0, stop_after: false, conditions, actions: vec![AutoAction::AddTag("x".into())] }
    }

    #[test]
    fn every_field_is_and_is_not() {
        use CondField::*;
        use CondOp::*;
        let cases: Vec<(CondField, &str, &str)> = vec![
            (Board, "1", "2"),
            (Client, "7", "8"),
            (Priority, "high", "low"),
            (Category, "3", "4"),
            (Tag, "VIP", "other"),
            (Contact, "9", "10"),
            (Status, "open", "closed"),
            (FromStatus, "new", "open"),
            (Hour, "20", "3"),
            (Weekday, "6", "1"),
        ];
        for (f, yes, no) in cases {
            assert!(held(c(f, Is, yes)), "{f:?} is {yes}");
            assert!(!held(c(f, Is, no)), "{f:?} is {no}");
            assert!(!held(c(f, IsNot, yes)), "{f:?} is not {yes}");
            assert!(held(c(f, IsNot, no)), "{f:?} is not {no}");
        }
    }

    #[test]
    fn a_passed_window_is_caught_up_once_and_a_future_one_waits() {
        use CondField::*;
        use CondOp::*;
        let day = vec![c(Hour, Between, "5-7")];
        assert_eq!(schedule_due(&day, 5, 1), ScheduleDue::OnTime);
        assert_eq!(schedule_due(&day, 3, 1), ScheduleDue::NotYet);
        assert_eq!(schedule_due(&day, 7, 1), ScheduleDue::CaughtUp { start: 5 });
        assert_eq!(schedule_due(&day, 22, 1), ScheduleDue::CaughtUp { start: 5 });
        let exact = vec![c(Hour, Is, "6")];
        assert_eq!(schedule_due(&exact, 6, 1), ScheduleDue::OnTime);
        assert_eq!(schedule_due(&exact, 9, 1), ScheduleDue::CaughtUp { start: 6 });
        // 18-8 wraps: after 8 its morning part has passed, so today's run is owed.
        let night = vec![c(Hour, Between, "18-8")];
        assert_eq!(schedule_due(&night, 2, 1), ScheduleDue::OnTime);
        assert_eq!(schedule_due(&night, 10, 1), ScheduleDue::CaughtUp { start: 0 });
        assert_eq!(schedule_due(&night, 19, 1), ScheduleDue::OnTime);
        // A weekday that does not hold is never caught up; "is not" is never late.
        let weekdays = vec![c(Hour, Between, "5-7"), c(Weekday, Between, "1-5")];
        assert_eq!(schedule_due(&weekdays, 9, 6), ScheduleDue::NotYet);
        assert_eq!(schedule_due(&weekdays, 9, 2), ScheduleDue::CaughtUp { start: 5 });
        assert_eq!(schedule_due(&[c(Hour, IsNot, "6")], 6, 1), ScheduleDue::NotYet);
    }

    fn invoice_facts() -> Facts {
        Facts { client_id: 7, owed_cents: 120_000, days_late: 12, invoice: true, ..Facts::default() }
    }

    #[test]
    fn invoice_conditions_look_at_the_amount_owed_and_the_days_late() {
        use CondField::*;
        use CondOp::*;
        let f = invoice_facts();
        let held = |c: Condition| check_condition(&c, &f, &NoNames).held;
        assert!(held(c(Amount, AtLeast, "1000")));
        assert!(held(c(Amount, AtLeast, "1200.00")));
        assert!(!held(c(Amount, AtLeast, "1200.01")));
        assert!(held(c(DaysLate, AtLeast, "7")));
        assert!(held(c(DaysLate, Is, "12")));
        assert!(!held(c(DaysLate, AtLeast, "30")));
        assert!(held(c(Client, Is, "7")));
        let text = check_condition(&c(DaysLate, AtLeast, "30"), &f, &NoNames).text;
        assert!(text.contains("invoice has 12") && !text.contains("ticket"), "{text}");
    }

    #[test]
    fn an_invoice_rule_may_only_look_at_invoices_and_only_open_a_ticket() {
        use CondField::*;
        use CondOp::*;
        let mk = |trigger, conditions: Vec<Condition>, actions: Vec<AutoAction>| Rule { actions, ..rule(trigger, conditions) };
        let open = vec![AutoAction::OpenClientTicket("Chase the invoice".into())];
        assert!(validate_rule(&mk(Trigger::InvoiceOverdue, vec![c(Amount, AtLeast, "500"), c(DaysLate, AtLeast, "3"), c(Client, Is, "7")], open.clone())).is_ok());
        assert!(validate_rule(&mk(Trigger::InvoiceReminderStep, vec![], open.clone())).is_ok());
        // Ticket things do not exist on an invoice, and the other way round.
        assert!(validate_rule(&mk(Trigger::InvoiceOverdue, vec![c(Priority, Is, "high")], open.clone())).is_err());
        assert!(validate_rule(&mk(Trigger::InvoiceOverdue, vec![], vec![AutoAction::AddTag("x".into())])).is_err());
        assert!(validate_rule(&mk(Trigger::TicketCreated, vec![c(Amount, AtLeast, "5")], vec![AutoAction::AddTag("x".into())])).is_err());
        assert!(validate_rule(&mk(Trigger::TicketCreated, vec![], open)).is_err());
        let mut on_board = mk(Trigger::InvoiceOverdue, vec![], vec![AutoAction::OpenClientTicket("x".into())]);
        on_board.board_id = Some(1);
        assert!(validate_rule(&on_board).is_err(), "an invoice belongs to no board");
        assert!(validate_rule(&mk(Trigger::InvoiceOverdue, vec![c(Amount, AtLeast, "lots")], vec![AutoAction::OpenClientTicket("x".into())])).is_err());
    }

    #[test]
    fn email_canned_reply_and_charge_actions_are_checked_when_saved() {
        let mk = |trigger, actions: Vec<AutoAction>| Rule { actions, ..rule(trigger, vec![]) };
        let ok = |a: AutoAction| validate_rule(&mk(Trigger::TicketCreated, vec![a]));
        assert!(ok(AutoAction::SendEmail("3".into())).is_ok());
        assert!(ok(AutoAction::SendEmail("abc".into())).unwrap_err().contains("an email template"));
        assert!(ok(AutoAction::SendCannedReply("2".into())).is_ok());
        assert!(ok(AutoAction::SendCannedReply("".into())).unwrap_err().contains("a canned response"));
        assert!(ok(AutoAction::AddCharge("4".into())).is_ok());
        assert!(ok(AutoAction::AddCharge("4:90".into())).is_ok());
        for bad in ["", "x", "4:0", "4:x", "0", "4:100001", "-1"] {
            assert!(ok(AutoAction::AddCharge(bad.into())).is_err(), "{bad}");
        }
        assert_eq!(parse_charge_value(" 4 : 90 "), Some((4, Some(90))));
        assert_eq!(parse_charge_value("4"), Some((4, None)));
        // An invoice rule may email and charge, not reply to a ticket.
        assert!(validate_rule(&mk(Trigger::InvoiceOverdue, vec![AutoAction::SendEmail("3".into()), AutoAction::AddCharge("4".into())])).is_ok());
        assert!(validate_rule(&mk(Trigger::InvoiceOverdue, vec![AutoAction::SendCannedReply("2".into())])).unwrap_err().contains("is for tickets"));
    }

    #[test]
    fn the_facts_line_says_what_the_conditions_saw() {
        let line = facts_text(&facts(), &NoNames);
        for part in ["board #1", "client #7", "priority High", "status Open", "came from New", "tags vip, Printer", "title \"Printer jams on tray 2\"", "20:00 Saturday"] {
            assert!(line.contains(part), "{line} should contain {part}");
        }
    }

    #[test]
    fn contains_matches_titles_and_tags_ignoring_case() {
        use CondField::*;
        use CondOp::*;
        assert!(held(c(TitleContains, Contains, "TRAY 2")));
        assert!(!held(c(TitleContains, Contains, "scanner")));
        assert!(held(c(Tag, Contains, "print")));
        assert!(!held(c(Tag, Contains, "network")));
        assert!(!held(c(TitleContains, Contains, "  ")), "an empty needle never matches");
    }

    #[test]
    fn priority_at_least_goes_by_rank() {
        use CondField::*;
        use CondOp::*;
        for (want, ok) in [("low", true), ("normal", true), ("high", true), ("urgent", false)] {
            assert_eq!(held(c(Priority, AtLeast, want)), ok, "High is at least {want}");
        }
        assert!(!held(c(Priority, AtLeast, "nonsense")));
    }

    #[test]
    fn hours_wrap_past_midnight_and_weekdays_are_inclusive() {
        use CondField::*;
        use CondOp::*;
        let at = |h: u32, w: &str| check_condition(&c(Hour, Between, w), &Facts { hour: h, ..facts() }, &NoNames).held;
        assert!(at(20, "18-8") && at(23, "18-8") && at(0, "18-8") && at(7, "18-8"));
        assert!(!at(8, "18-8") && !at(12, "18-8") && !at(17, "18-8"), "to is exclusive");
        assert!(at(9, "9-17") && at(16, "9-17") && !at(17, "9-17") && !at(8, "9-17"));
        let day = |d: u32, w: &str| check_condition(&c(Weekday, Between, w), &Facts { weekday: d, ..facts() }, &NoNames).held;
        assert!(day(1, "1-5") && day(5, "1-5") && !day(6, "1-5") && !day(7, "1-5"));
        assert!(day(6, "6-7") && day(7, "6-1") && day(1, "6-1") && !day(3, "6-1"), "a weekend window wraps");
        assert!(held(c(Hour, AtLeast, "18")) && !held(c(Hour, AtLeast, "21")));
    }

    #[test]
    fn a_missing_value_in_the_facts_never_matches_is_and_always_matches_is_not() {
        let none = Facts { category_id: None, contact_id: None, priority_id: None, status_id: None, from_status_id: None, tags: vec![], ..facts() };
        for f in [CondField::Category, CondField::Contact] {
            assert!(!check_condition(&c(f, CondOp::Is, "3"), &none, &NoNames).held);
            assert!(check_condition(&c(f, CondOp::IsNot, "3"), &none, &NoNames).held);
        }
        assert!(!check_condition(&c(CondField::Priority, CondOp::Is, "high"), &none, &NoNames).held);
        assert!(!check_condition(&c(CondField::Tag, CondOp::Is, "vip"), &none, &NoNames).held);
        assert!(check_condition(&c(CondField::Tag, CondOp::IsNot, "vip"), &none, &NoNames).held);
    }

    #[test]
    fn a_comparison_that_does_not_exist_never_holds_and_says_so() {
        let v = check_condition(&c(CondField::Board, CondOp::Contains, "1"), &facts(), &NoNames);
        assert!(!v.held && v.text.contains("does not exist"), "{}", v.text);
        let v = check_condition(&c(CondField::Hour, CondOp::Between, "x-y"), &facts(), &NoNames);
        assert!(!v.held && v.text.contains("not a window"), "{}", v.text);
        let v = check_condition(&c(CondField::Hour, CondOp::Between, "9-30"), &facts(), &NoNames);
        assert!(!v.held, "hour out of range");
    }

    #[test]
    fn a_verdict_says_what_was_wanted_and_what_the_ticket_has() {
        let v = check_condition(&c(CondField::Priority, CondOp::Is, "urgent"), &facts(), &NoNames);
        assert_eq!(v.text, "Priority is Urgent, ticket has High: no");
        let v = check_condition(&c(CondField::Weekday, CondOp::Between, "1-5"), &facts(), &NoNames);
        assert_eq!(v.text, "Weekday is between 1-5, ticket has Saturday: no");
    }

    #[test]
    fn names_are_used_when_known() {
        struct N;
        impl Names for N {
            fn name(&self, f: CondField, id: Id) -> Option<String> {
                (f == CondField::Client && id == 7).then(|| "Acme".to_string())
            }
        }
        let v = check_condition(&c(CondField::Client, CondOp::Is, "7"), &facts(), &N);
        assert!(v.text.starts_with("Client is Acme, ticket has Acme"), "{}", v.text);
    }

    #[test]
    fn evaluation_orders_not_for_this_then_loops_then_the_switch_then_conditions() {
        let mut r = rule(Trigger::TicketCreated, vec![c(CondField::Priority, CondOp::Is, "high"), c(CondField::Client, CondOp::Is, "8")]);
        // Another trigger or board: not for this.
        assert_eq!(evaluate(&r, Trigger::StatusChanged, &facts(), &[], &NoNames).outcome, Outcome::NotForThis);
        r.board_id = Some(2);
        assert_eq!(evaluate(&r, Trigger::TicketCreated, &facts(), &[], &NoNames).outcome, Outcome::NotForThis);
        r.board_id = Some(1);
        // Every condition is checked and reported; one failing means no match.
        let e = evaluate(&r, Trigger::TicketCreated, &facts(), &[], &NoNames);
        assert_eq!((e.outcome, e.why.len()), (Outcome::NotMatched, 2));
        assert!(e.why[0].ends_with("yes") && e.why[1].ends_with("no"));
        r.conditions.pop();
        assert_eq!(evaluate(&r, Trigger::TicketCreated, &facts(), &[], &NoNames).outcome, Outcome::Fires);
        // Switched off.
        r.enabled = false;
        let e = evaluate(&r, Trigger::TicketCreated, &facts(), &[], &NoNames);
        assert_eq!(e.outcome, Outcome::Skipped);
        assert!(e.why_text().contains("switched off"));
        // Loop protection comes before the switch and the conditions.
        r.enabled = true;
        let e = evaluate(&r, Trigger::TicketCreated, &facts(), &[4, 1], &NoNames);
        assert_eq!(e.outcome, Outcome::Skipped);
        assert!(e.why_text().contains("run itself"), "{}", e.why_text());
        // A rule with no conditions fires on every such event.
        r.conditions.clear();
        let e = evaluate(&r, Trigger::TicketCreated, &facts(), &[], &NoNames);
        assert_eq!(e.why_text(), "no conditions: every such event");
        assert_eq!(e.outcome, Outcome::Fires);
    }

    #[test]
    fn a_rule_in_the_chain_is_skipped_and_the_depth_is_capped() {
        assert_eq!(loop_guard(1, &[]), None);
        assert_eq!(loop_guard(1, &[2, 3]), None);
        assert!(loop_guard(2, &[2, 3]).unwrap().contains("run itself"));
        let chain: Vec<Id> = (10..10 + MAX_CHAIN_DEPTH as i64).collect();
        assert!(loop_guard(1, &chain).unwrap().contains("too deep"));
        assert_eq!(loop_guard(1, &chain[..chain.len() - 1]), None, "one short of the cap still runs");
    }

    #[test]
    fn rules_run_by_position_then_id_for_the_board_and_the_global_ones() {
        let mk = |id: Id, board: Option<Id>, position: i64| Rule { id, board_id: board, position, ..rule(Trigger::TicketCreated, vec![]) };
        let rules = vec![mk(1, None, 20), mk(2, Some(1), 10), mk(3, Some(2), 0), mk(4, None, 10), mk(5, Some(1), 20)];
        let order: Vec<Id> = rules_in_order(&rules, 1).iter().map(|r| r.id).collect();
        assert_eq!(order, vec![2, 4, 1, 5], "position, then id; the other board's rule is not in it");
        let order: Vec<Id> = rules_in_order(&rules, 2).iter().map(|r| r.id).collect();
        assert_eq!(order, vec![3, 4, 1]);
        assert!(rules_in_order(&rules, 9).iter().all(|r| r.board_id.is_none()));
    }

    #[test]
    fn a_rule_form_is_checked_when_saved() {
        let ok = rule(Trigger::TicketCreated, vec![c(CondField::Priority, CondOp::Is, "urgent")]);
        assert!(validate_rule(&ok).is_ok());
        let mut r = ok.clone();
        r.name = "  ".into();
        assert!(validate_rule(&r).unwrap_err().contains("name"));
        let mut r = ok.clone();
        r.actions.clear();
        assert!(validate_rule(&r).unwrap_err().contains("action"));
        for bad in [AutoAction::SetPriority("huge".into()), AutoAction::SetStatus("gone".into()), AutoAction::Assign("bob".into()), AutoAction::SetBoard("".into()), AutoAction::AddNote(" ".into()), AutoAction::AddTag("".into()), AutoAction::OpenLinkedTicket("".into())] {
            let mut r = ok.clone();
            r.actions = vec![bad.clone()];
            assert!(validate_rule(&r).is_err(), "{bad:?}");
        }
        for good in [AutoAction::SetPriority("urgent".into()), AutoAction::SetStatus("open".into()), AutoAction::Assign("".into()), AutoAction::Assign("3".into()), AutoAction::SetBoard("2".into())] {
            let mut r = ok.clone();
            r.actions = vec![good.clone()];
            assert!(validate_rule(&r).is_ok(), "{good:?}");
        }
        let mut r = ok.clone();
        r.conditions = vec![c(CondField::Board, CondOp::Contains, "1")];
        assert!(validate_rule(&r).unwrap_err().contains("does not exist"));
        r.conditions = vec![c(CondField::Hour, CondOp::Between, "late")];
        assert!(validate_rule(&r).unwrap_err().contains("not a window"));
        r.conditions = vec![c(CondField::Client, CondOp::Is, " ")];
        assert!(validate_rule(&r).unwrap_err().contains("needs a value"));
        // A schedule rule says when it runs.
        let mut s = rule(Trigger::Schedule, vec![]);
        assert!(validate_rule(&s).unwrap_err().contains("Hour of the day"));
        s.conditions = vec![c(CondField::Hour, CondOp::Is, "8")];
        assert!(validate_rule(&s).is_ok());
    }

    #[test]
    fn local_time_follows_the_zone() {
        // 2026-12-14 10:38 UTC is Monday 05:38 in New York and 10:38 in UTC.
        assert_eq!(local_hour_weekday("America/New_York", 1_797_244_680), (5, 1));
        assert_eq!(local_hour_weekday("UTC", 1_797_244_680), (10, 1));
        assert_eq!(local_hour_weekday("Nowhere/Land", 1_797_244_680), (10, 1));
    }

    #[test]
    fn trigger_keys_round_trip_and_rules_are_plain_json() {
        for t in Trigger::ALL {
            assert_eq!(Trigger::from_key(t.key()), Some(t));
            assert!(!t.label().is_empty());
        }
        assert_eq!(Trigger::from_key("nope"), None);
        let r = rule(Trigger::StatusChanged, vec![c(CondField::Status, CondOp::Is, "resolved")]);
        let json = serde_json::to_string(&r).unwrap();
        assert_eq!(serde_json::from_str::<Rule>(&json).unwrap(), r);
        assert!(json.contains("\"kind\":\"add_tag\""), "{json}");
    }
}
