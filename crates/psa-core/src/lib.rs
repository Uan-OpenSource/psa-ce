//! PSA core: the rules both UI shells share. No UI, no storage, no clock:
//! every function that needs "now" takes it as unix seconds.

use serde::{Deserialize, Serialize};

mod billing;
mod calendar;
mod invoice;
mod client_summary;
mod sla;
mod access;
mod dashboard;
mod charges;
mod updates;
mod email;
pub mod templates;
pub use templates::*;
mod recurring;
mod prepaid;
mod credits;
pub use credits::*;
mod queue_columns;
pub use queue_columns::*;
mod merge;
pub use merge::*;
mod teams;
pub use teams::*;
mod assignment;
pub use assignment::*;
mod time_rules;
pub use time_rules::*;
mod cost;
pub use cost::*;
mod saved_view;
mod search;
pub use saved_view::*;
pub use search::*;
mod reminders;
pub use reminders::*;
mod glance;
pub use glance::*;
mod ticket_schedule;
pub use ticket_schedule::*;
mod checklists;
pub use checklists::*;
mod links;
pub use links::*;
mod timers;
pub use timers::*;
mod usage;
pub use usage::*;
mod products;
pub use products::*;
mod renewals;
pub use renewals::*;
mod timesheets;
mod reports;
pub use reports::*;
mod assets;
mod asset_io;
pub use asset_io::*;
mod interactions;
mod accounting;
pub use accounting::*;
mod level;
pub use level::*;
mod action1;
pub use action1::*;
mod intake;
pub use intake::*;
mod nodes;
pub use nodes::*;
mod quotes;
pub use quotes::*;
mod schedule;
pub use schedule::*;
mod projects;
pub use projects::*;
mod automation;
pub use automation::*;
mod surveys;
pub use surveys::*;
pub mod integrations;
pub use integrations::*;
pub use interactions::*;
pub use assets::*;
pub use timesheets::*;
pub use access::*;
pub use dashboard::*;
pub use charges::*;
pub use updates::*;
pub use email::*;
pub use recurring::*;
pub use prepaid::*;
pub use billing::*;
pub use calendar::*;
pub use invoice::*;
pub use client_summary::*;
pub use sla::*;
mod workflow;
pub use workflow::*;
mod outside_clients;
pub use outside_clients::*;

pub type Id = i64;
/// Unix seconds, UTC.
pub type Ts = i64;

// ---------------------------------------------------------------- status

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    New,
    Open,
    WaitingOnClient,
    WaitingOnVendor,
    Resolved,
    Closed,
}

impl Status {
    pub const ALL: [Status; 6] = [
        Status::New,
        Status::Open,
        Status::WaitingOnClient,
        Status::WaitingOnVendor,
        Status::Resolved,
        Status::Closed,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Status::New => "New",
            Status::Open => "Open",
            Status::WaitingOnClient => "Waiting on client",
            Status::WaitingOnVendor => "Waiting on vendor",
            Status::Resolved => "Resolved",
            Status::Closed => "Closed",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Status::New => "new",
            Status::Open => "open",
            Status::WaitingOnClient => "waiting_on_client",
            Status::WaitingOnVendor => "waiting_on_vendor",
            Status::Resolved => "resolved",
            Status::Closed => "closed",
        }
    }

    pub fn from_key(s: &str) -> Option<Status> {
        Status::ALL.into_iter().find(|x| x.key() == s)
    }

    /// Still needs work from us or the client (counts toward the queue).
    pub fn is_active(self) -> bool {
        !matches!(self, Status::Resolved | Status::Closed)
    }

    /// The response clock runs only while the ball is in our court.
    pub fn clock_runs(self) -> bool {
        matches!(self, Status::New | Status::Open)
    }

    /// Moves allowed from this status, in the order a tech would want them offered.
    pub fn allowed_next(self) -> &'static [Status] {
        use Status::*;
        match self {
            New => &[Open, WaitingOnClient, WaitingOnVendor, Resolved, Closed],
            Open => &[WaitingOnClient, WaitingOnVendor, Resolved, Closed],
            WaitingOnClient => &[Open, WaitingOnVendor, Resolved, Closed],
            WaitingOnVendor => &[Open, WaitingOnClient, Resolved, Closed],
            Resolved => &[Closed, Open],
            Closed => &[Open],
        }
    }

    pub fn can_move_to(self, to: Status) -> bool {
        self.allowed_next().contains(&to)
    }
}

// ---------------------------------------------------------------- priority

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum Priority {
    Low,
    Normal,
    High,
    Urgent,
}

impl Priority {
    pub const ALL: [Priority; 4] = [Priority::Urgent, Priority::High, Priority::Normal, Priority::Low];

    pub fn label(self) -> &'static str {
        match self {
            Priority::Low => "Low",
            Priority::Normal => "Normal",
            Priority::High => "High",
            Priority::Urgent => "Urgent",
        }
    }
    pub fn key(self) -> &'static str {
        match self {
            Priority::Low => "low",
            Priority::Normal => "normal",
            Priority::High => "high",
            Priority::Urgent => "urgent",
        }
    }
    pub fn from_key(s: &str) -> Option<Priority> {
        Priority::ALL.into_iter().find(|x| x.key() == s)
    }
    /// Higher sorts first in the queue.
    pub fn rank(self) -> i64 {
        match self {
            Priority::Urgent => 3,
            Priority::High => 2,
            Priority::Normal => 1,
            Priority::Low => 0,
        }
    }
    /// The first version's response targets, in minutes; the "Standard" SLA policy every
    /// file starts with uses them (see `default_target`).
    pub fn response_target_min(self) -> i64 {
        match self {
            Priority::Urgent => 60,
            Priority::High => 4 * 60,
            Priority::Normal => 24 * 60,
            Priority::Low => 3 * 24 * 60,
        }
    }
}

// ---------------------------------------------------------------- records

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Client {
    pub id: Id,
    pub name: String,
    pub phone: String,
    pub notes: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Contact {
    pub id: Id,
    pub client_id: Id,
    pub name: String,
    pub email: String,
    pub phone: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Tech {
    pub id: Id,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Ticket {
    pub id: Id,
    /// Shown to people as T-000123.
    pub number: i64,
    pub client_id: Id,
    pub contact_id: Option<Id>,
    pub title: String,
    /// The old fixed status the rules read: the base of `status_id` (#77).
    pub status: Status,
    /// The status row the ticket is in (#77).
    pub status_id: Id,
    pub priority_id: Id,
    pub assignee_id: Option<Id>,
    pub created_at: Ts,
    pub updated_at: Ts,
    /// First time a tech replied or moved it out of New; stops the response clock.
    pub first_response_at: Option<Ts>,
    pub board_id: Id,
    pub category_id: Option<Id>,
    /// When the work is promised by (optional, set by a person; separate from the SLA).
    pub due_at: Option<Ts>,
    pub reply: ReplyStatus,
    /// SLA deadlines of the clocks running now, kept by the store from `sla_clocks` so the
    /// queue can sort and count by them. None while a clock is paused or met.
    pub response_due_at: Option<Ts>,
    pub resolution_due_at: Option<Ts>,
}

/// How ticket numbers are shown: a company prefix and a minimum number of digits.
/// The number itself is a sequence that never restarts; only its look changes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TicketNumbering {
    pub prefix: String,
    pub digits: u32,
}

impl Default for TicketNumbering {
    fn default() -> Self {
        TicketNumbering { prefix: "T-".into(), digits: 6 }
    }
}

pub const PREFIX_MAX: usize = 10;
pub const DIGITS_MAX: u32 = 10;

impl TicketNumbering {
    /// "T-000123"; numbers longer than `digits` are shown whole.
    pub fn format(&self, number: i64) -> String {
        format!("{}{:0w$}", self.prefix, number, w = self.digits as usize)
    }

    /// Finds the number in any form a person might type: "TIC-000042", "tic42", "#42",
    /// "42", and the first version's "T-000042". None when the text is not a ticket number.
    pub fn parse(&self, text: &str) -> Option<i64> {
        let t = text.trim();
        let lower = t.to_lowercase();
        let mut prefixes = vec![self.prefix.to_lowercase(), self.prefix.trim_end_matches(['-', '_', '/', '#']).to_lowercase()];
        prefixes.extend(["t-".to_string(), "t".to_string(), "#".to_string(), String::new()]);
        prefixes.into_iter().find_map(|p| {
            let rest = lower.strip_prefix(p.as_str())?;
            let digits = rest.trim_start_matches(['-', '#', ' ']);
            if digits.is_empty() || !digits.chars().all(|c| c.is_ascii_digit()) {
                return None;
            }
            digits.parse::<i64>().ok().filter(|n| *n > 0)
        })
    }
}

/// Refusals for the numbering setting.
pub fn validate_numbering(n: &TicketNumbering) -> Result<(), String> {
    if n.prefix.chars().count() > PREFIX_MAX {
        return Err(format!("Keep the prefix to {PREFIX_MAX} characters or fewer."));
    }
    if !n.prefix.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '/' | '#')) {
        return Err("Use letters, digits, - _ / or # in the prefix (no spaces).".into());
    }
    if n.prefix.ends_with(|c: char| c.is_ascii_digit()) {
        return Err("End the prefix with a letter or a mark, not a digit, so the number stays readable.".into());
    }
    if !(1..=DIGITS_MAX).contains(&n.digits) {
        return Err(format!("Choose between 1 and {DIGITS_MAX} digits."));
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Note {
    pub id: Id,
    pub ticket_id: Id,
    pub author_id: Option<Id>,
    pub body: String,
    /// Internal notes are for techs only; public ones would go to the client (portal later).
    pub internal: bool,
    pub at: Ts,
    /// The update's kind (#49); None on notes from before the composer.
    pub kind: Option<UpdateKind>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StatusChange {
    pub id: Id,
    pub ticket_id: Id,
    pub by_id: Option<Id>,
    /// The status rows (#77), with their colours.
    pub from: Chip,
    pub to: Chip,
    pub at: Ts,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TimeEntry {
    pub id: Id,
    pub ticket_id: Id,
    pub tech_id: Id,
    pub started_at: Ts,
    /// None while the timer runs.
    pub ended_at: Option<Ts>,
    pub billable: bool,
    pub note: String,
    /// None only on entries from before work types (layout 7).
    pub work_type_id: Option<Id>,
    /// The update this time was logged with (#49).
    pub note_id: Option<Id>,
}

impl TimeEntry {
    pub fn minutes(&self, now: Ts) -> i64 {
        let end = self.ended_at.unwrap_or(now);
        ((end - self.started_at).max(0) + 59) / 60
    }
    pub fn running(&self) -> bool {
        self.ended_at.is_none()
    }
}

// ---------------------------------------------------------------- boards and categories

/// A board groups tickets (Helpdesk, Projects, Alerts) and gives new tickets its defaults.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Board {
    pub id: Id,
    pub name: String,
    pub default_tech_id: Option<Id>,
    pub default_priority_id: Id,
    /// None uses the company's default SLA policy.
    pub sla_policy_id: Option<Id>,
    pub retired: bool,
}

/// A category on one board. A subcategory has a top-level category of the same board as parent.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Category {
    pub id: Id,
    pub board_id: Id,
    pub parent_id: Option<Id>,
    pub name: String,
    pub retired: bool,
}

pub const NAME_MAX: usize = 60;

/// Names for boards, categories, calendars, policies and work types. `what` is "board", "category"...
pub fn validate_name(what: &str, name: &str) -> Result<(), String> {
    let n = name.trim();
    if n.is_empty() {
        return Err(format!("Give the {what} a name."));
    }
    if n.chars().count() > NAME_MAX {
        return Err(format!("Keep the {what} name under {NAME_MAX} characters."));
    }
    Ok(())
}

/// Where a new category may hang: on its board, under an active top-level category.
pub fn validate_category_parent(board_id: Id, parent: &Category) -> Result<(), String> {
    if parent.board_id != board_id {
        return Err("That parent category is on another board.".into());
    }
    if parent.parent_id.is_some() {
        return Err("Subcategories go one level deep: choose a top-level category as the parent.".into());
    }
    if parent.retired {
        return Err("That parent category is retired.".into());
    }
    Ok(())
}

/// A ticket's category must be on its board and not retired (nor under a retired parent).
pub fn validate_ticket_category(board: &Board, cat: &Category, parent: Option<&Category>) -> Result<(), String> {
    if cat.board_id != board.id {
        return Err(format!("That category is not on the {} board.", board.name));
    }
    if cat.retired || parent.is_some_and(|p| p.retired) {
        return Err("That category is retired. Choose another.".into());
    }
    Ok(())
}

/// New tickets and moves go only to active boards.
pub fn validate_board_open(board: &Board) -> Result<(), String> {
    if board.retired {
        return Err(format!("The {} board is retired. Choose another board.", board.name));
    }
    Ok(())
}

/// The last active board cannot be retired: new tickets need somewhere to go.
pub fn validate_retire_board(board: &Board, active_boards: usize) -> Result<(), String> {
    if !board.retired && active_boards <= 1 {
        return Err("This is the only active board. Add another board before retiring it.".into());
    }
    Ok(())
}

/// What a new ticket gets when the form leaves priority or assignee to the board.
pub fn board_defaults(t: &NewTicket, board: &Board) -> (Id, Option<Id>) {
    let tech = match t.assign {
        Assign::BoardDefault => board.default_tech_id,
        Assign::Unassigned => None,
        Assign::Tech(id) => Some(id),
    };
    (t.priority_id.unwrap_or(board.default_priority_id), tech)
}

/// "Hardware › Printer" for a subcategory, "Hardware" for a top-level one.
pub fn category_label(cat: &Category, parent: Option<&Category>) -> String {
    match parent {
        Some(p) => format!("{} \u{203A} {}", p.name, cat.name),
        None => cat.name.clone(),
    }
}

// ---------------------------------------------------------------- reply status

/// Who answers next. A public reply from a tech hands the ball to the client; a reply from
/// the client hands it back. The SLA clocks pause while it waits on the client.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, PartialOrd, Ord, Default)]
#[serde(rename_all = "snake_case")]
pub enum ReplyStatus {
    #[default]
    WaitingOnUs,
    WaitingOnClient,
}

impl ReplyStatus {
    pub const ALL: [ReplyStatus; 2] = [ReplyStatus::WaitingOnUs, ReplyStatus::WaitingOnClient];
    pub fn label(self) -> &'static str {
        match self {
            ReplyStatus::WaitingOnUs => "Waiting on us",
            ReplyStatus::WaitingOnClient => "Waiting on client",
        }
    }
    pub fn key(self) -> &'static str {
        match self {
            ReplyStatus::WaitingOnUs => "waiting_on_us",
            ReplyStatus::WaitingOnClient => "waiting_on_client",
        }
    }
    pub fn from_key(s: &str) -> Option<ReplyStatus> {
        ReplyStatus::ALL.into_iter().find(|x| x.key() == s)
    }
}

/// Who wrote a note, as far as the reply status cares.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoteFrom {
    /// A tech's note only techs see.
    TechInternal,
    /// A tech's reply the client sees.
    TechPublic,
    /// The client's own reply (typed in for them now; email later).
    Client,
}

/// The reply status after a note, or None when the note does not change it.
pub fn reply_after_note(from: NoteFrom) -> Option<ReplyStatus> {
    match from {
        NoteFrom::TechInternal => None,
        NoteFrom::TechPublic => Some(ReplyStatus::WaitingOnClient),
        NoteFrom::Client => Some(ReplyStatus::WaitingOnUs),
    }
}

/// Whether SLA time counts in this state: the ticket is with us (New or Open) and not
/// waiting on the client's reply. Waiting statuses, Resolved and Closed stop it.
pub fn sla_clock_runs(status: Status, reply: ReplyStatus) -> bool {
    status.clock_runs() && reply == ReplyStatus::WaitingOnUs
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReplyChange {
    pub id: Id,
    pub ticket_id: Id,
    pub by_id: Option<Id>,
    pub from: ReplyStatus,
    pub to: ReplyStatus,
    pub at: Ts,
}

// ---------------------------------------------------------------- work types

/// What kind of work a time entry is (remote support, onsite, travel...). Its billable flag
/// is the default for new entries; invoicing reads the type later.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkType {
    pub id: Id,
    pub name: String,
    pub billable: bool,
    pub retired: bool,
}

/// New time needs an active work type.
pub fn check_work_type(wt: Option<&WorkType>) -> Result<&WorkType, String> {
    match wt {
        None => Err("Choose a work type for the time.".into()),
        Some(w) if w.retired => Err(format!("{} is retired. Choose another work type.", w.name)),
        Some(w) => Ok(w),
    }
}

/// Billable unless the person said otherwise: the type's default.
pub fn entry_billable(wt: &WorkType, chosen: Option<bool>) -> bool {
    chosen.unwrap_or(wt.billable)
}

/// Time on a ticket for one work type.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TypeTotal {
    pub work_type_id: Option<Id>,
    pub name: String,
    pub minutes: i64,
    pub billable_minutes: i64,
}

/// Totals per work type, by name; entries from before work types come last as "No type".
pub fn time_by_type(entries: &[TimeEntry], types: &[WorkType], now: Ts) -> Vec<TypeTotal> {
    let mut out: Vec<TypeTotal> = vec![];
    for e in entries {
        let i = match out.iter().position(|t| t.work_type_id == e.work_type_id) {
            Some(i) => i,
            None => {
                let name = e
                    .work_type_id
                    .and_then(|id| types.iter().find(|t| t.id == id))
                    .map(|t| t.name.clone())
                    .unwrap_or_else(|| "No type".into());
                out.push(TypeTotal { work_type_id: e.work_type_id, name, minutes: 0, billable_minutes: 0 });
                out.len() - 1
            }
        };
        let m = e.minutes(now);
        out[i].minutes += m;
        if e.billable {
            out[i].billable_minutes += m;
        }
    }
    out.sort_by(|a, b| a.work_type_id.is_none().cmp(&b.work_type_id.is_none()).then(a.name.to_lowercase().cmp(&b.name.to_lowercase())));
    out
}

// ---------------------------------------------------------------- input + validation

/// Who a new ticket goes to (#44): the board's default tech unless the form chose; "Unassigned"
/// on purpose is a choice, not the same as "not chosen".
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Assign {
    /// Not chosen: the board's default tech, or nobody when the board has none.
    #[default]
    BoardDefault,
    /// Nobody, even when the board has a default tech.
    Unassigned,
    Tech(Id),
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct NewTicket {
    pub client_id: Id,
    pub contact_id: Option<Id>,
    pub title: String,
    /// A priority row; None takes the board's default.
    pub priority_id: Option<Id>,
    /// The board default, nobody on purpose, or a tech.
    pub assign: Assign,
    /// Optional first note (the problem as reported).
    pub description: String,
    /// None puts the ticket on the first active board.
    pub board_id: Option<Id>,
    pub category_id: Option<Id>,
}

pub const TITLE_MAX: usize = 200;
pub const NOTE_MAX: usize = 20_000;

/// Refusals are plain sentences the screen shows as they are.
pub fn validate_new_ticket(t: &NewTicket) -> Result<(), String> {
    let title = t.title.trim();
    if t.client_id <= 0 {
        return Err("Choose the client this ticket is for.".into());
    }
    if title.is_empty() {
        return Err("Give the ticket a short title.".into());
    }
    if title.chars().count() > TITLE_MAX {
        return Err(format!("Keep the title under {TITLE_MAX} characters."));
    }
    if t.description.chars().count() > NOTE_MAX {
        return Err(format!("Keep the description under {NOTE_MAX} characters."));
    }
    Ok(())
}

pub fn validate_note(body: &str) -> Result<(), String> {
    let b = body.trim();
    if b.is_empty() {
        return Err("Write something before adding the note.".into());
    }
    if b.chars().count() > NOTE_MAX {
        return Err(format!("Keep the note under {NOTE_MAX} characters."));
    }
    Ok(())
}

pub fn validate_move(from: Status, to: Status) -> Result<(), String> {
    if from == to {
        return Err(format!("The ticket is already {}.", to.label().to_lowercase()));
    }
    if !from.can_move_to(to) {
        return Err(format!(
            "A {} ticket cannot go straight to {}.",
            from.label().to_lowercase(),
            to.label().to_lowercase()
        ));
    }
    Ok(())
}

/// The moves "Resolve and close" makes from a status: both, or only the close when already resolved.
pub fn resolve_close_steps(from: Status) -> Result<Vec<Status>, String> {
    match from {
        Status::Closed => Err("The ticket is already closed.".into()),
        Status::Resolved => Ok(vec![Status::Closed]),
        _ => Ok(vec![Status::Resolved, Status::Closed]),
    }
}

/// Resolving and closing in one step needs a closing note the client can read.
pub fn validate_closing_note(body: &str) -> Result<(), String> {
    if body.trim().is_empty() {
        return Err("Write a closing note first: what was done and how it ended.".into());
    }
    validate_note(body)
}

pub fn validate_client_name(name: &str) -> Result<(), String> {
    let n = name.trim();
    if n.is_empty() {
        return Err("Give the client a name.".into());
    }
    if n.chars().count() > 120 {
        return Err("Keep the client name under 120 characters.".into());
    }
    Ok(())
}

// ---------------------------------------------------------------- due date and tags

/// Past its due date and still needing work.
pub fn due_overdue(t: &Ticket, now: Ts) -> bool {
    t.status.is_active() && t.due_at.is_some_and(|d| d < now)
}

pub fn validate_due(t: &Ticket, due: Option<Ts>) -> Result<(), String> {
    match due {
        Some(d) if d < t.created_at => Err("The due date is before the ticket was opened.".into()),
        _ => Ok(()),
    }
}

pub const TAG_MAX: usize = 30;

/// A tag in use and how many active tickets carry it (for the queue's tag picker).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TagCount {
    pub tag: String,
    pub tickets: i64,
}

/// Tags are short words, stored lower case with dashes for spaces: " VIP Client" is "vip-client".
pub fn normalize_tag(text: &str) -> Result<String, String> {
    let t = text.trim().trim_start_matches('#').trim();
    if t.is_empty() {
        return Err("Type a tag first.".into());
    }
    let tag: String = t.split_whitespace().collect::<Vec<_>>().join("-").to_lowercase();
    if tag.chars().count() > TAG_MAX {
        return Err(format!("Keep a tag under {TAG_MAX} characters."));
    }
    if !tag.chars().all(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | '.' | '/')) {
        return Err("Use letters, digits and - _ . / in tags.".into());
    }
    Ok(tag)
}

// ---------------------------------------------------------------- queue

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct TicketFilter {
    /// Status rows; empty means "all active" (kind open or waiting).
    pub status_ids: Vec<Id>,
    pub client_id: Option<Id>,
    /// Some(None) = unassigned only.
    pub assignee: Option<Option<Id>>,
    pub text: String,
    pub board_id: Option<Id>,
    /// A top-level category also finds its subcategories.
    pub category_id: Option<Id>,
    /// One tag, in any case (normalized before matching).
    pub tag: Option<String>,
    /// One priority row (#47, #77).
    pub priority_id: Option<Id>,
    /// A set a dashboard figure opens (#47). A set of finished tickets looks at resolved and
    /// closed ones when no status is chosen.
    pub set: Option<TicketSet>,
    /// One team, the person's teams, or no team (#79).
    pub team: Option<TeamSel>,
    /// Only tickets this person watches (#79).
    pub watching: Option<Id>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum SortColumn {
    /// Priority high to low, then oldest first. The queue's working order.
    #[default]
    Queue,
    Number,
    Client,
    Title,
    Status,
    Priority,
    Assignee,
    Updated,
    /// Youngest first when ascending.
    Age,
    /// The next SLA deadline (response or resolution), soonest first when ascending;
    /// tickets with no running clock go last.
    Sla,
    /// Minutes logged.
    Logged,
    Board,
    /// Soonest first when ascending; tickets with no due date go last either way.
    Due,
    /// Waiting on us first when ascending.
    Reply,
    /// When the ticket began waiting on us (its newest hand-back, or when it was made), longest
    /// waiting first when ascending (#47).
    Waiting,
    /// The ticket's charge total (#66), highest first when descending.
    Charges,
    /// The billing status (#66) in a fixed order when ascending: time not charged, pending, on a
    /// draft, invoiced, covered, non-billable.
    Billing,
    /// The team's name (#79); tickets with no team go last.
    Team,
}

impl SortColumn {
    pub const ALL: [SortColumn; 18] = [
        SortColumn::Queue, SortColumn::Number, SortColumn::Client, SortColumn::Title,
        SortColumn::Status, SortColumn::Priority, SortColumn::Assignee, SortColumn::Updated,
        SortColumn::Age, SortColumn::Sla, SortColumn::Logged, SortColumn::Board, SortColumn::Due, SortColumn::Reply, SortColumn::Waiting,
        SortColumn::Charges, SortColumn::Billing, SortColumn::Team,
    ];
}

/// The Response column: "2h 05m", "late 30m", or empty when the clock is not running.
pub fn fmt_response(due_in_min: Option<i64>) -> String {
    match due_in_min {
        Some(m) if m < 0 => format!("late {}", fmt_minutes(-m)),
        Some(m) => fmt_minutes(m),
        None => String::new(),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Sort {
    pub column: SortColumn,
    pub descending: bool,
}

/// One queue row: what both shells draw.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TicketRow {
    pub id: Id,
    pub reference: String,
    pub title: String,
    pub client_name: String,
    /// The status row, with its colour (#77).
    pub status: Chip,
    pub status_kind: StatusKind,
    pub priority: Chip,
    pub assignee_name: Option<String>,
    pub updated_at: Ts,
    pub age_min: i64,
    /// The nearer deadline of the running SLA clocks, and which clock it is.
    pub sla_due_at: Option<Ts>,
    pub sla_kind: Option<SlaKind>,
    /// A running SLA clock is past its deadline.
    pub overdue: bool,
    pub minutes_logged: i64,
    pub board_name: String,
    pub reply: ReplyStatus,
    pub due_at: Option<Ts>,
    pub due_overdue: bool,
    pub tags: Vec<String>,
    /// What the ticket's own charges bill (#50).
    pub charges_total: billing::Cents,
    pub billing: BillingStatus,
    /// The reference of the ticket this one was merged into (#80).
    #[serde(default)]
    pub merged_into: Option<String>,
    /// The ticket's team (#79).
    #[serde(default)]
    pub team: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Page<T> {
    pub rows: Vec<T>,
    pub total: i64,
    pub offset: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct QueueCounts {
    pub active: i64,
    pub unassigned: i64,
    pub overdue: i64,
    pub mine: i64,
}

// ---------------------------------------------------------------- timeline

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TimelineItem {
    Created { at: Ts, by: Option<String> },
    Note { at: Ts, by: Option<String>, body: String, internal: bool, update_kind: Option<String> },
    Status { at: Ts, by: Option<String>, from: Chip, to: Chip },
    Time { at: Ts, by: String, minutes: i64, running: bool, billable: bool, note: String, work_type: Option<String> },
    Reply { at: Ts, by: Option<String>, from: ReplyStatus, to: ReplyStatus },
    /// A change of the ticket's assignee or team (#93).
    Assignment { at: Ts, by: Option<String>, field: AssignField, text: String, starting: bool },
    /// An item of a ticket that was merged into this one (#80), with that ticket's reference.
    FromMerged { reference: String, item: Box<TimelineItem> },
}

impl TimelineItem {
    pub fn at(&self) -> Ts {
        match self {
            TimelineItem::Created { at, .. }
            | TimelineItem::Note { at, .. }
            | TimelineItem::Status { at, .. }
            | TimelineItem::Time { at, .. }
            | TimelineItem::Reply { at, .. }
            | TimelineItem::Assignment { at, .. } => *at,
            TimelineItem::FromMerged { item, .. } => item.at(),
        }
    }
    fn order(&self) -> u8 {
        match self {
            TimelineItem::FromMerged { item, .. } => item.order(),
            TimelineItem::Created { .. } => 0,
            TimelineItem::Status { .. } => 1,
            TimelineItem::Note { .. } => 2,
            TimelineItem::Time { .. } => 3,
            TimelineItem::Reply { .. } => 4,
            TimelineItem::Assignment { .. } => 5,
        }
    }
}

/// Oldest first; equal times keep a stable kind order (after items of merged tickets are added).
pub fn sort_ticket_timeline(items: &mut [TimelineItem]) {
    items.sort_by(|a, b| a.at().cmp(&b.at()).then(a.order().cmp(&b.order())));
}

/// The one timeline builder. Every view of a ticket's history calls this, so a new
/// record kind added here shows everywhere.
pub fn build_timeline(
    ticket: &Ticket,
    notes: &[Note],
    changes: &[StatusChange],
    time: &[TimeEntry],
    replies: &[ReplyChange],
    assignments: &[AssignmentChange],
    types: &[WorkType],
    tech_name: &dyn Fn(Option<Id>) -> Option<String>,
    now: Ts,
) -> Vec<TimelineItem> {
    let mut out = vec![TimelineItem::Created { at: ticket.created_at, by: None }];
    out.extend(notes.iter().map(|n| TimelineItem::Note {
        at: n.at,
        by: tech_name(n.author_id),
        body: n.body.clone(),
        internal: n.internal,
        update_kind: n.kind.map(|k| k.label().to_string()),
    }));
    out.extend(changes.iter().map(|c| TimelineItem::Status {
        at: c.at,
        by: tech_name(c.by_id),
        from: c.from.clone(),
        to: c.to.clone(),
    }));
    out.extend(time.iter().map(|e| TimelineItem::Time {
        // Time logged with an update sits right after it (#49).
        at: e.note_id.and_then(|n| notes.iter().find(|x| x.id == n)).map(|n| n.at).unwrap_or(e.started_at),
        by: tech_name(Some(e.tech_id)).unwrap_or_else(|| "Unknown".into()),
        minutes: e.minutes(now),
        running: e.running(),
        billable: e.billable,
        note: e.note.clone(),
        work_type: e.work_type_id.and_then(|id| types.iter().find(|t| t.id == id)).map(|t| t.name.clone()),
    }));
    out.extend(replies.iter().map(|r| TimelineItem::Reply { at: r.at, by: tech_name(r.by_id), from: r.from, to: r.to }));
    out.extend(assignments.iter().map(|a| TimelineItem::Assignment { at: a.at, by: tech_name(a.by_id), field: a.field, text: a.text(), starting: a.starting }));
    // Oldest first; equal times keep a stable kind order.
    out.sort_by(|a, b| a.at().cmp(&b.at()).then(a.order().cmp(&b.order())));
    out
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TicketDetail {
    pub ticket: Ticket,
    pub reference: String,
    pub client: Client,
    pub contact: Option<Contact>,
    pub assignee_name: Option<String>,
    pub board: Board,
    /// "Hardware › Printer", or None.
    pub category_label: Option<String>,
    pub tags: Vec<String>,
    pub due_overdue: bool,
    /// The status rows the ticket can move to now (its board's active rows the lifecycle allows).
    pub allowed_next: Vec<StatusDef>,
    pub status: Chip,
    pub priority: Chip,
    /// The policy that applies (contract, else board, else company default) and its calendar.
    pub policy: SlaPolicy,
    pub calendar_name: String,
    pub sla: SlaClocks,
    /// A running SLA clock is past its deadline.
    pub overdue: bool,
    pub minutes_logged: i64,
    pub billable_minutes: i64,
    /// Logged time split by work type.
    pub time_by_type: Vec<TypeTotal>,
    /// The current tech's running timer on this ticket, if any.
    pub running_timer: Option<TimeEntry>,
    pub timeline: Vec<TimelineItem>,
    /// The ticket's charges (#50), oldest first.
    pub charges: Vec<Charge>,
    pub billing: BillingStatus,
    /// Billable time entries nothing will bill: (entry id, minutes).
    pub uncharged: Vec<(Id, i64)>,
    /// The ticket this one was merged into (#80): it is closed and read-only.
    pub merged_into: Option<MergedRef>,
    /// The tickets merged into this one; their timelines, time and charges are included above.
    pub merged_from: Vec<MergedRef>,
    /// The ticket's team and the people watching it (#79).
    pub team: Option<NamedRef>,
    pub watchers: Vec<Watcher>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ClientRow {
    pub id: Id,
    pub name: String,
    pub phone: String,
    pub contacts: i64,
    pub open_tickets: i64,
}

// ---------------------------------------------------------------- formatting

/// "45m", "3h 05m", "2d 4h".
pub fn fmt_minutes(m: i64) -> String {
    let neg = m < 0;
    let m = m.abs();
    let s = if m < 60 {
        format!("{m}m")
    } else if m < 24 * 60 {
        format!("{}h {:02}m", m / 60, m % 60)
    } else {
        format!("{}d {}h", m / (24 * 60), (m % (24 * 60)) / 60)
    };
    if neg {
        format!("-{s}")
    } else {
        s
    }
}

/// Hours with two decimals for billing ("1.25"), rounded to the hundredth half away from zero
/// (7 minutes is 0.1166 h: "0.12"), the same rule as money.
pub fn fmt_hours(m: i64) -> String {
    let h = billing::round_div(m as i128 * 100, 60);
    let s = format!("{}.{:02}", h.abs() / 100, h.abs() % 100);
    if h < 0 { format!("-{s}") } else { s }
}

/// UTC "2026-12-14 06:38". Shells may show local time instead; this is the fallback.
pub fn fmt_utc(ts: Ts) -> String {
    let days = ts.div_euclid(86_400);
    let secs = ts.rem_euclid(86_400);
    let (y, mo, d) = civil_from_days(days);
    format!("{y:04}-{mo:02}-{d:02} {:02}:{:02}", secs / 3600, (secs % 3600) / 60)
}

// Howard Hinnant's days-to-civil algorithm.
pub(crate) fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ticket(status: Status, priority: Priority, created: Ts) -> Ticket {
        Ticket {
            id: 1,
            number: 1,
            client_id: 1,
            contact_id: None,
            title: "x".into(),
            status,
            status_id: status.builtin_id(),
            priority_id: priority.builtin_id(),
            assignee_id: None,
            created_at: created,
            updated_at: created,
            first_response_at: None,
            board_id: 1,
            category_id: None,
            due_at: None,
            reply: ReplyStatus::WaitingOnUs,
            response_due_at: None,
            resolution_due_at: None,
        }
    }

    #[test]
    fn reply_status_follows_notes_and_pauses_the_clock() {
        assert_eq!(reply_after_note(NoteFrom::TechPublic), Some(ReplyStatus::WaitingOnClient));
        assert_eq!(reply_after_note(NoteFrom::Client), Some(ReplyStatus::WaitingOnUs));
        assert_eq!(reply_after_note(NoteFrom::TechInternal), None);
        assert!(sla_clock_runs(Status::Open, ReplyStatus::WaitingOnUs));
        assert!(!sla_clock_runs(Status::Open, ReplyStatus::WaitingOnClient));
        assert!(!sla_clock_runs(Status::WaitingOnClient, ReplyStatus::WaitingOnUs));
        assert!(!sla_clock_runs(Status::Resolved, ReplyStatus::WaitingOnUs));
        for r in ReplyStatus::ALL {
            assert_eq!(ReplyStatus::from_key(r.key()), Some(r));
        }
    }

    #[test]
    fn due_dates_and_tags() {
        let mut t = ticket(Status::Open, Priority::Normal, 1000);
        assert!(!due_overdue(&t, 5000));
        t.due_at = Some(4000);
        assert!(!due_overdue(&t, 4000));
        assert!(due_overdue(&t, 4001));
        t.status = Status::Resolved;
        assert!(!due_overdue(&t, 9999), "finished work is not overdue");
        assert!(validate_due(&t, Some(999)).unwrap_err().contains("before the ticket was opened"));
        assert!(validate_due(&t, Some(1000)).is_ok());
        assert!(validate_due(&t, None).is_ok());
        assert_eq!(normalize_tag(" #VIP  Client ").unwrap(), "vip-client");
        assert_eq!(normalize_tag("m365").unwrap(), "m365");
        assert!(normalize_tag("  # ").unwrap_err().contains("Type a tag"));
        assert!(normalize_tag("a,b").unwrap_err().contains("Use letters"));
        assert!(normalize_tag(&"x".repeat(TAG_MAX + 1)).is_err());
    }

    fn board(id: Id, retired: bool) -> Board {
        Board { id, name: format!("B{id}"), default_tech_id: Some(7), default_priority_id: Priority::High.builtin_id(), sla_policy_id: None, retired }
    }
    fn cat(id: Id, board_id: Id, parent_id: Option<Id>, retired: bool) -> Category {
        Category { id, board_id, parent_id, name: format!("C{id}"), retired }
    }

    #[test]
    fn board_and_category_rules() {
        assert!(validate_name("board", "  ").unwrap_err().contains("Give the board a name"));
        assert!(validate_name("category", &"x".repeat(NAME_MAX + 1)).is_err());
        assert!(validate_name("board", "Helpdesk").is_ok());
        // Parents: same board, top level, active.
        assert!(validate_category_parent(1, &cat(5, 1, None, false)).is_ok());
        assert!(validate_category_parent(2, &cat(5, 1, None, false)).unwrap_err().contains("another board"));
        assert!(validate_category_parent(1, &cat(6, 1, Some(5), false)).unwrap_err().contains("one level"));
        assert!(validate_category_parent(1, &cat(5, 1, None, true)).unwrap_err().contains("retired"));
        // A ticket's category.
        let b = board(1, false);
        assert!(validate_ticket_category(&b, &cat(5, 1, None, false), None).is_ok());
        assert!(validate_ticket_category(&b, &cat(5, 2, None, false), None).unwrap_err().contains("not on the B1 board"));
        assert!(validate_ticket_category(&b, &cat(6, 1, Some(5), false), Some(&cat(5, 1, None, true))).unwrap_err().contains("retired"));
        assert!(validate_board_open(&board(2, true)).unwrap_err().contains("retired"));
        assert!(validate_retire_board(&b, 1).unwrap_err().contains("only active board"));
        assert!(validate_retire_board(&b, 2).is_ok());
        assert!(validate_retire_board(&board(3, true), 1).is_ok(), "restoring is always allowed");
        assert_eq!(category_label(&cat(6, 1, Some(5), false), Some(&cat(5, 1, None, false))), "C5 \u{203A} C6");
    }

    #[test]
    fn new_tickets_take_board_defaults_unless_given() {
        let b = board(1, false);
        let t = NewTicket { client_id: 1, title: "x".into(), ..Default::default() };
        assert_eq!(board_defaults(&t, &b), (Priority::High.builtin_id(), Some(7)));
        let t = NewTicket { priority_id: Some(Priority::Low.builtin_id()), assign: Assign::Tech(3), ..t };
        assert_eq!(board_defaults(&t, &b), (Priority::Low.builtin_id(), Some(3)));
        // #44: unassigned on purpose stays unassigned even when the board has a default tech;
        // not chosen still takes the default.
        let t = NewTicket { assign: Assign::Unassigned, ..t };
        assert_eq!(board_defaults(&t, &b), (Priority::Low.builtin_id(), None));
        let t = NewTicket { assign: Assign::BoardDefault, ..t };
        assert_eq!(board_defaults(&t, &b), (Priority::Low.builtin_id(), Some(7)));
        assert_eq!(board_defaults(&t, &Board { default_tech_id: None, ..b }), (Priority::Low.builtin_id(), None), "no board default: nobody");
        // How the form sends each choice.
        assert_eq!(serde_json::to_string(&Assign::BoardDefault).unwrap(), r#""board_default""#);
        assert_eq!(serde_json::to_string(&Assign::Unassigned).unwrap(), r#""unassigned""#);
        assert_eq!(serde_json::from_str::<Assign>(r#"{"tech":4}"#).unwrap(), Assign::Tech(4));
    }

    #[test]
    fn every_status_can_reach_open_or_closed_and_never_itself() {
        for s in Status::ALL {
            assert!(!s.can_move_to(s), "{s:?} moves to itself");
            if s != Status::Closed {
                assert!(s.can_move_to(Status::Closed) || s == Status::Closed);
            }
            if s != Status::Open {
                assert!(s.can_move_to(Status::Open) || s == Status::New, "{s:?} cannot reopen");
            }
        }
    }

    #[test]
    fn closed_only_reopens() {
        assert_eq!(Status::Closed.allowed_next(), &[Status::Open]);
        assert!(validate_move(Status::Closed, Status::Resolved).is_err());
        assert!(validate_move(Status::Open, Status::Open).unwrap_err().contains("already"));
        assert!(validate_move(Status::New, Status::Open).is_ok());
    }

    #[test]
    fn resolve_and_close_steps() {
        for s in [Status::New, Status::Open, Status::WaitingOnClient, Status::WaitingOnVendor] {
            let steps = resolve_close_steps(s).unwrap();
            assert_eq!(steps, vec![Status::Resolved, Status::Closed]);
            // Every step is an allowed move, so the history reads as two ordinary changes.
            assert!(s.can_move_to(steps[0]) && steps[0].can_move_to(steps[1]), "{s:?}");
        }
        assert_eq!(resolve_close_steps(Status::Resolved).unwrap(), vec![Status::Closed]);
        assert!(resolve_close_steps(Status::Closed).unwrap_err().contains("already closed"));
        assert!(validate_closing_note("  ").unwrap_err().contains("closing note"));
        assert!(validate_closing_note("Replaced the toner.").is_ok());
    }

    #[test]
    fn work_types_default_billable_and_split_totals() {
        let remote = WorkType { id: 1, name: "Remote support".into(), billable: true, retired: false };
        let travel = WorkType { id: 2, name: "Travel".into(), billable: false, retired: false };
        let old = WorkType { id: 3, name: "Old".into(), billable: true, retired: true };
        assert!(check_work_type(None).unwrap_err().contains("Choose a work type"));
        assert!(check_work_type(Some(&old)).unwrap_err().contains("Old is retired"));
        assert_eq!(check_work_type(Some(&remote)).unwrap().id, 1);
        assert!(entry_billable(&remote, None));
        assert!(!entry_billable(&travel, None));
        assert!(entry_billable(&travel, Some(true)), "the person can override the default");
        let e = |id, wt, mins: i64, billable| TimeEntry { id, ticket_id: 1, tech_id: 1, started_at: 0, ended_at: Some(mins * 60), billable, note: String::new(), work_type_id: wt, note_id: None };
        let entries = vec![e(1, Some(2), 30, false), e(2, Some(1), 20, true), e(3, None, 5, true), e(4, Some(1), 10, false)];
        let totals = time_by_type(&entries, &[remote.clone(), travel.clone()], 0);
        let flat: Vec<(&str, i64, i64)> = totals.iter().map(|t| (t.name.as_str(), t.minutes, t.billable_minutes)).collect();
        assert_eq!(flat, vec![("Remote support", 30, 20), ("Travel", 30, 0), ("No type", 5, 5)]);
    }

    #[test]
    fn keys_round_trip() {
        for s in Status::ALL {
            assert_eq!(Status::from_key(s.key()), Some(s));
        }
        for p in Priority::ALL {
            assert_eq!(Priority::from_key(p.key()), Some(p));
        }
        assert_eq!(Status::from_key("nope"), None);
    }

    #[test]
    fn validation_sentences() {
        let mut n = NewTicket { client_id: 0, title: "x".into(), ..Default::default() };
        assert!(validate_new_ticket(&n).unwrap_err().contains("client"));
        n.client_id = 1;
        n.title = "   ".into();
        assert!(validate_new_ticket(&n).unwrap_err().contains("title"));
        n.title = "a".repeat(TITLE_MAX + 1);
        assert!(validate_new_ticket(&n).is_err());
        n.title = "Printer offline".into();
        assert!(validate_new_ticket(&n).is_ok());
        assert!(validate_note("  ").is_err());
        assert!(validate_client_name("").is_err());
    }

    #[test]
    fn time_entry_minutes_round_up_and_run() {
        let e = TimeEntry {
            id: 1,
            ticket_id: 1,
            tech_id: 1,
            started_at: 0,
            ended_at: Some(61),
            billable: true,
            note: String::new(),
            work_type_id: Some(1),
            note_id: None,
        };
        assert_eq!(e.minutes(0), 2);
        let r = TimeEntry { ended_at: None, ..e };
        assert!(r.running());
        assert_eq!(r.minutes(600), 10);
    }

    #[test]
    fn timeline_is_ordered_and_names_people() {
        let t = ticket(Status::Open, Priority::Normal, 100);
        let notes = vec![Note { id: 1, ticket_id: 1, author_id: Some(7), body: "hi".into(), internal: true, at: 300, kind: Some(UpdateKind::Diagnosis) }];
        let changes = vec![StatusChange { id: 1, ticket_id: 1, by_id: Some(7), from: Chip::of_status(Status::New), to: Chip::of_status(Status::Open), at: 200 }];
        let time = vec![TimeEntry { id: 1, ticket_id: 1, tech_id: 7, started_at: 250, ended_at: None, billable: true, note: "".into(), work_type_id: Some(1), note_id: None }];
        let types = vec![WorkType { id: 1, name: "Remote support".into(), billable: true, retired: false }];
        let name = |id: Option<Id>| id.map(|_| "Sam".to_string());
        let replies = vec![ReplyChange { id: 1, ticket_id: 1, by_id: Some(7), from: ReplyStatus::WaitingOnUs, to: ReplyStatus::WaitingOnClient, at: 300 }];
        let tl = build_timeline(&t, &notes, &changes, &time, &replies, &[], &types, &name, 850);
        let kinds: Vec<_> = tl.iter().map(|i| i.at()).collect();
        assert_eq!(kinds, vec![100, 200, 250, 300, 300]);
        assert!(matches!(tl[4], TimelineItem::Reply { to: ReplyStatus::WaitingOnClient, .. }), "a reply change sorts after the note that caused it");
        assert!(matches!(&tl[3], TimelineItem::Note { update_kind: Some(k), .. } if k == "Diagnosis"), "#49: an update shows its kind");
        // Time logged with the update sits right after it, not at its start.
        let linked = vec![TimeEntry { note_id: Some(1), ended_at: Some(290), ..time[0].clone() }];
        let tl2 = build_timeline(&t, &notes, &changes, &linked, &[], &[], &types, &name, 850);
        assert!(matches!((&tl2[2], &tl2[3]), (TimelineItem::Note { .. }, TimelineItem::Time { at: 300, .. })), "{tl2:?}");
        match &tl[2] {
            TimelineItem::Time { minutes, running, by, work_type, .. } => {
                assert_eq!(work_type.as_deref(), Some("Remote support"));
                assert_eq!(*minutes, 10);
                assert!(*running);
                assert_eq!(by, "Sam");
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn formatting() {
        assert_eq!(fmt_minutes(45), "45m");
        assert_eq!(fmt_minutes(185), "3h 05m");
        assert_eq!(fmt_minutes(3 * 1440 + 120), "3d 2h");
        assert_eq!(fmt_minutes(-30), "-30m");
        assert_eq!(fmt_hours(75), "1.25");
        assert_eq!(fmt_utc(0), "1970-01-01 00:00");
        assert_eq!(fmt_utc(1_797_244_680), "2026-12-14 10:38");
        assert_eq!(TicketNumbering::default().format(42), "T-000042");
        assert_eq!(fmt_response(Some(-30)), "late 30m");
        assert_eq!(fmt_response(Some(125)), "2h 05m");
        assert_eq!(fmt_response(None), "");
        let n = TicketNumbering::default();
        assert_eq!(n.parse("T-000042"), Some(42));
        assert_eq!(n.parse("t42"), Some(42));
        assert_eq!(n.parse("42"), Some(42));
        assert_eq!(n.parse("printer 42"), None);
        assert_eq!(n.parse("T-0"), None);
    }

    #[test]
    fn numbering_formats_and_finds_any_form() {
        let n = TicketNumbering { prefix: "TIC-".into(), digits: 4 };
        assert_eq!(n.format(42), "TIC-0042");
        assert_eq!(n.format(123_456), "TIC-123456", "longer numbers are shown whole");
        for form in ["TIC-0042", "tic-42", "TIC42", "tic 42", "T-000042", "t42", "#42", "42", "0042", "  TIC-0042 "] {
            assert_eq!(n.parse(form), Some(42), "{form}");
        }
        for not in ["", "TIC-", "printer", "TIC-4x", "42 printers", "TIC-0", "XYZ-42"] {
            assert_eq!(n.parse(not), None, "{not}");
        }
        let bare = TicketNumbering { prefix: String::new(), digits: 1 };
        assert_eq!(bare.format(7), "7");
        assert_eq!(bare.parse("7"), Some(7));
        assert!(validate_numbering(&n).is_ok());
        assert!(validate_numbering(&bare).is_ok());
        let bad = |prefix: &str, digits| validate_numbering(&TicketNumbering { prefix: prefix.into(), digits }).unwrap_err();
        assert!(bad("TIC2", 6).contains("not a digit"));
        assert!(bad("T K", 6).contains("no spaces"));
        assert!(bad("ABCDEFGHIJK", 6).contains("10 characters"));
        assert!(bad("T-", 0).contains("between 1 and 10"));
        assert!(bad("T-", 11).contains("between 1 and 10"));
    }
}
