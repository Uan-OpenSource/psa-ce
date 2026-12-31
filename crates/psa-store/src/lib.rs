//! PSA storage and the `Desk` facade. Callers use only
//! `Desk`; the rules live in `psa-core`, the SQL lives here.

use psa_core::*;
use rusqlite::{params, Connection, OptionalExtension, Row};
use std::path::{Path, PathBuf};

mod billing;
mod invoice;
mod client_summary;
mod users;
mod dashboard;
mod charges;
mod prepaid;
mod updates;
mod pending;
mod mail;
mod recurring;
mod credits;
mod reminders;
mod glance;
mod ticket_schedule;
mod checklists;
mod links;
mod timers;
pub use timers::TimerStop;
mod usage;
pub use usage::UsageLine;
mod products;
mod renewals;
mod escalations;
mod timesheets;
pub use timesheets::SheetDetail;
mod reports;
pub use reports::{LineItem, LineItemRef};
mod assets;
mod asset_io;
pub use asset_io::{AssetImportBatch, AssetImportDone, AssetListRow};
pub use assets::AssetLink;
mod nodes;
pub use nodes::{NodeLineState, NodePeriod, NodeSnapshot};
mod interactions;
pub use interactions::TimelineParts;
mod accounting;
mod level;
pub use level::{LevelAlertRow, LevelGroupRow, LevelSeenAlert};
mod action1;
pub use action1::{Action1Endpoint, Action1OrgRow, Action1Update, Action1Vuln, ClientPatch};
mod intake;
mod integrations;
pub use integrations::{IntegrationMapping, IntegrationRun};
mod quotes;
pub use quotes::{QuoteBilled, QuoteListRow};
mod schedule;
pub use schedule::UnscheduledTicket;
mod projects;
pub use projects::ProjectTemplateRow;
mod surveys;
pub use surveys::TicketSurvey;
mod card_payments;
mod credit_expiry;
mod ticket_merge;
mod ticket_teams;
mod assign_history;
mod time_rules;
mod cost_rates;
mod saved_views;
mod prefs;
mod search;
pub use ticket_teams::WatchMailRow;
pub use ticket_merge::MergeCandidate;
pub use credit_expiry::CreditExpiryChange;
pub use card_payments::{CardOutcome, CardPaymentRow, PaymentLink, RefundEffect};
pub use intake::{AttachmentRow, IntakeOutcome, UnsortedMail};
pub use reminders::ReminderRow;
pub use mail::NewMail;
pub use pending::PendingCharge;
pub use charges::NewCharge;
pub use updates::{NewUpdate, PostedUpdate};
pub use invoice::{BilledTime, GenerateReport};
mod seed;
mod workflow;
pub(crate) use workflow::{priority_defs_in, priority_text, status_defs_in};
mod automation;
mod templates;
pub use templates::{EditedTemplate, TemplateVersion};
pub use automation::{AutomationLogRow, DryRunRow};

pub use psa_core;

/// One step per layout after the first. A new file runs SCHEMA_V1 and then every step, so
/// fresh and upgraded files take the same path. Never edit a step once a file may exist at it.
type Step = fn(&rusqlite::Transaction) -> rusqlite::Result<()>;
const STEPS: &[Step] = &[layout2, layout3, layout4, layout5, layout6, layout7, billing::layout8, billing::layout9, billing::layout10, billing::layout11, billing::layout12, billing::layout13, invoice::layout14, invoice::layout15, client_summary::layout16, invoice::layout17, users::layout18, charges::layout19, updates::layout20, mail::layout21, recurring::layout22, prepaid::layout23, credits::layout24, reminders::layout25, dashboard::layout26, ticket_schedule::layout27, checklists::layout28, links::layout29, timers::layout30, usage::layout31, products::layout32, renewals::layout33, escalations::layout34, timesheets::layout35, escalations::layout36, reports::layout37, assets::layout38, interactions::layout39, accounting::layout40, level::layout41, action1::layout42, intake::layout43, nodes::layout44, asset_io::layout45, integrations::layout46, quotes::layout47, schedule::layout48, projects::layout49, surveys::layout50, card_payments::layout51, card_payments::layout52, quotes::layout53, card_payments::layout54, quotes::layout55, quotes::layout56, level::layout57, automation::layout58, automation::layout59, templates::layout60, workflow::layout61, credit_expiry::layout62, ticket_merge::layout63, ticket_teams::layout64, assign_history::layout65, time_rules::layout66, cost_rates::layout67, saved_views::layout68, prefs::layout69, search::layout70, prefs::layout71];
pub const LAYOUT: i64 = 1 + STEPS.len() as i64;

/// Layout 1: the first version's tables.
const SCHEMA_V1: &str = r#"
CREATE TABLE clients (
  id INTEGER PRIMARY KEY,
  name TEXT NOT NULL,
  phone TEXT NOT NULL DEFAULT '',
  notes TEXT NOT NULL DEFAULT ''
);
CREATE TABLE contacts (
  id INTEGER PRIMARY KEY,
  client_id INTEGER NOT NULL REFERENCES clients(id),
  name TEXT NOT NULL,
  email TEXT NOT NULL DEFAULT '',
  phone TEXT NOT NULL DEFAULT ''
);
CREATE INDEX contacts_client ON contacts(client_id);
CREATE TABLE techs (
  id INTEGER PRIMARY KEY,
  name TEXT NOT NULL
);
CREATE TABLE tickets (
  id INTEGER PRIMARY KEY,
  number INTEGER NOT NULL UNIQUE,
  client_id INTEGER NOT NULL REFERENCES clients(id),
  contact_id INTEGER REFERENCES contacts(id),
  title TEXT NOT NULL,
  status TEXT NOT NULL,
  priority TEXT NOT NULL,
  prio_rank INTEGER NOT NULL,
  assignee_id INTEGER REFERENCES techs(id),
  created_at INTEGER NOT NULL,
  updated_at INTEGER NOT NULL,
  first_response_at INTEGER
);
CREATE INDEX tickets_status ON tickets(status);
CREATE INDEX tickets_client ON tickets(client_id);
CREATE INDEX tickets_assignee ON tickets(assignee_id);
CREATE INDEX tickets_queue ON tickets(prio_rank DESC, created_at, number);
CREATE TABLE notes (
  id INTEGER PRIMARY KEY,
  ticket_id INTEGER NOT NULL REFERENCES tickets(id),
  author_id INTEGER REFERENCES techs(id),
  body TEXT NOT NULL,
  internal INTEGER NOT NULL,
  at INTEGER NOT NULL
);
CREATE INDEX notes_ticket ON notes(ticket_id);
CREATE TABLE status_changes (
  id INTEGER PRIMARY KEY,
  ticket_id INTEGER NOT NULL REFERENCES tickets(id),
  by_id INTEGER REFERENCES techs(id),
  from_status TEXT NOT NULL,
  to_status TEXT NOT NULL,
  at INTEGER NOT NULL
);
CREATE INDEX status_changes_ticket ON status_changes(ticket_id);
CREATE TABLE time_entries (
  id INTEGER PRIMARY KEY,
  ticket_id INTEGER NOT NULL REFERENCES tickets(id),
  tech_id INTEGER NOT NULL REFERENCES techs(id),
  started_at INTEGER NOT NULL,
  ended_at INTEGER,
  billable INTEGER NOT NULL,
  note TEXT NOT NULL DEFAULT ''
);
CREATE INDEX time_ticket ON time_entries(ticket_id);
CREATE UNIQUE INDEX time_one_running_per_tech ON time_entries(tech_id) WHERE ended_at IS NULL;
-- Notes, status changes and time are history: never deleted.
CREATE TRIGGER notes_no_delete BEFORE DELETE ON notes BEGIN SELECT RAISE(ABORT, 'notes are history'); END;
CREATE TRIGGER notes_no_update BEFORE UPDATE ON notes BEGIN SELECT RAISE(ABORT, 'notes are history'); END;
CREATE TRIGGER changes_no_delete BEFORE DELETE ON status_changes BEGIN SELECT RAISE(ABORT, 'status changes are history'); END;
CREATE TRIGGER changes_no_update BEFORE UPDATE ON status_changes BEGIN SELECT RAISE(ABORT, 'status changes are history'); END;
CREATE TRIGGER time_no_delete BEFORE DELETE ON time_entries BEGIN SELECT RAISE(ABORT, 'time entries are history'); END;
CREATE TABLE settings (
  key TEXT PRIMARY KEY,
  value TEXT NOT NULL
);
"#;

/// Layout 7 (#12): work types for time entries. Older entries keep no type ("No type").
fn layout7(tx: &rusqlite::Transaction) -> rusqlite::Result<()> {
    tx.execute_batch(
        r#"
CREATE TABLE work_types (
  id INTEGER PRIMARY KEY,
  name TEXT NOT NULL,
  billable INTEGER NOT NULL,
  retired INTEGER NOT NULL DEFAULT 0
);
CREATE UNIQUE INDEX work_types_name ON work_types(name COLLATE NOCASE);
INSERT INTO work_types(id, name, billable) VALUES
  (1, 'Remote support', 1), (2, 'Onsite', 1), (3, 'Project', 1), (4, 'Admin', 0), (5, 'Travel', 0);
ALTER TABLE time_entries ADD COLUMN work_type_id INTEGER;
"#,
    )
}

/// Reply-status history for tickets whose status was worked out from their notes (layout 4
/// upgrades, sample data): one change to "waiting on client" at the newest public note.
pub(crate) const BACKFILL_REPLY_HISTORY: &str = "INSERT INTO reply_changes(ticket_id, by_id, from_reply, to_reply, at) \
     SELECT t.id, n.author_id, 'waiting_on_us', 'waiting_on_client', n.at FROM tickets t \
     JOIN notes n ON n.id = (SELECT m.id FROM notes m WHERE m.ticket_id=t.id AND m.internal=0 ORDER BY m.at DESC, m.id DESC LIMIT 1) \
     WHERE t.reply='waiting_on_client' AND NOT EXISTS (SELECT 1 FROM reply_changes r WHERE r.ticket_id=t.id);";

/// Layout 6 (#11): SLA policies (targets per priority, a calendar), the company default,
/// a policy per board, and each ticket's running deadlines.
fn layout6(tx: &rusqlite::Transaction) -> rusqlite::Result<()> {
    tx.execute_batch(
        r#"
CREATE TABLE sla_policies (
  id INTEGER PRIMARY KEY,
  name TEXT NOT NULL,
  calendar_id INTEGER NOT NULL REFERENCES calendars(id),
  retired INTEGER NOT NULL DEFAULT 0
);
CREATE UNIQUE INDEX sla_policies_name ON sla_policies(name COLLATE NOCASE);
CREATE TABLE sla_targets (
  policy_id INTEGER NOT NULL REFERENCES sla_policies(id),
  priority TEXT NOT NULL,
  response_min INTEGER NOT NULL,
  resolution_min INTEGER NOT NULL,
  PRIMARY KEY (policy_id, priority)
);
INSERT INTO sla_policies(id, name, calendar_id) VALUES (1, 'Standard', 1);
INSERT INTO settings(key, value) VALUES ('default_sla_policy', '1') ON CONFLICT(key) DO UPDATE SET value=excluded.value;
ALTER TABLE boards ADD COLUMN sla_policy_id INTEGER;
ALTER TABLE tickets ADD COLUMN response_due_at INTEGER;
ALTER TABLE tickets ADD COLUMN resolution_due_at INTEGER;
CREATE INDEX tickets_response_due ON tickets(response_due_at);
CREATE INDEX tickets_resolution_due ON tickets(resolution_due_at);
"#,
    )?;
    for p in Priority::ALL {
        let t = default_target(p);
        tx.execute(
            "INSERT INTO sla_targets(policy_id, priority, response_min, resolution_min) VALUES (1,?1,?2,?3)",
            params![p.key(), t.response_min, t.resolution_min],
        )?;
    }
    tx.execute_batch(BACKFILL_REPLY_HISTORY)?;
    recompute_sla(tx, None)
}

/// Layout 5 (#10): business-hours calendars. Two to start: always (24/7, which is how the
/// first version counted) and a weekday office in New York, both editable.
fn layout5(tx: &rusqlite::Transaction) -> rusqlite::Result<()> {
    tx.execute_batch(
        r#"
CREATE TABLE calendars (
  id INTEGER PRIMARY KEY,
  name TEXT NOT NULL,
  time_zone TEXT NOT NULL,
  week TEXT NOT NULL,
  holidays TEXT NOT NULL DEFAULT '',
  retired INTEGER NOT NULL DEFAULT 0
);
CREATE UNIQUE INDEX calendars_name ON calendars(name COLLATE NOCASE);
INSERT INTO calendars(id, name, time_zone, week) VALUES
  (1, 'Always (24/7)', 'UTC', '0-1440;0-1440;0-1440;0-1440;0-1440;0-1440;0-1440'),
  (2, 'Office hours', 'America/New_York', '480-1020;480-1020;480-1020;480-1020;480-1020;;');
"#,
    )
}

/// A ticket waits on the client when its newest public note is a tech's.
pub(crate) const DERIVE_REPLY: &str = "UPDATE tickets SET reply='waiting_on_client' WHERE \
     (SELECT author_id FROM notes n WHERE n.ticket_id=tickets.id AND n.internal=0 ORDER BY n.at DESC, n.id DESC LIMIT 1) IS NOT NULL;";

/// Layout 4 (#8): reply status (who answers next) and its history.
fn layout4(tx: &rusqlite::Transaction) -> rusqlite::Result<()> {
    tx.execute_batch(
        r#"
ALTER TABLE tickets ADD COLUMN reply TEXT NOT NULL DEFAULT 'waiting_on_us';
CREATE TABLE reply_changes (
  id INTEGER PRIMARY KEY,
  ticket_id INTEGER NOT NULL REFERENCES tickets(id),
  by_id INTEGER REFERENCES techs(id),
  from_reply TEXT NOT NULL,
  to_reply TEXT NOT NULL,
  at INTEGER NOT NULL
);
CREATE INDEX reply_changes_ticket ON reply_changes(ticket_id);
CREATE TRIGGER replies_no_delete BEFORE DELETE ON reply_changes BEGIN SELECT RAISE(ABORT, 'reply changes are history'); END;
CREATE TRIGGER replies_no_update BEFORE UPDATE ON reply_changes BEGIN SELECT RAISE(ABORT, 'reply changes are history'); END;
"#,
    )?;
    tx.execute_batch(DERIVE_REPLY)
}

/// Layout 3 (#7): due date and tags.
fn layout3(tx: &rusqlite::Transaction) -> rusqlite::Result<()> {
    tx.execute_batch(
        r#"
ALTER TABLE tickets ADD COLUMN due_at INTEGER;
CREATE INDEX tickets_due ON tickets(due_at);
CREATE TABLE ticket_tags (
  ticket_id INTEGER NOT NULL REFERENCES tickets(id),
  tag TEXT NOT NULL
);
CREATE UNIQUE INDEX ticket_tags_one ON ticket_tags(ticket_id, tag);
CREATE INDEX ticket_tags_tag ON ticket_tags(tag);
"#,
    )
}

/// Layout 2 (#5): boards and categories. Every existing ticket goes on Helpdesk.
fn layout2(tx: &rusqlite::Transaction) -> rusqlite::Result<()> {
    tx.execute_batch(
        r#"
CREATE TABLE boards (
  id INTEGER PRIMARY KEY,
  name TEXT NOT NULL,
  default_tech_id INTEGER REFERENCES techs(id),
  default_priority TEXT NOT NULL DEFAULT 'normal',
  retired INTEGER NOT NULL DEFAULT 0
);
CREATE UNIQUE INDEX boards_name ON boards(name COLLATE NOCASE);
CREATE TABLE categories (
  id INTEGER PRIMARY KEY,
  board_id INTEGER NOT NULL REFERENCES boards(id),
  parent_id INTEGER REFERENCES categories(id),
  name TEXT NOT NULL,
  retired INTEGER NOT NULL DEFAULT 0
);
CREATE UNIQUE INDEX categories_name ON categories(board_id, COALESCE(parent_id, 0), name COLLATE NOCASE);
INSERT INTO boards(id, name) VALUES (1, 'Helpdesk');
ALTER TABLE tickets ADD COLUMN board_id INTEGER NOT NULL DEFAULT 1;
ALTER TABLE tickets ADD COLUMN category_id INTEGER;
CREATE INDEX tickets_board ON tickets(board_id, category_id);
"#,
    )
}

/// Where the data file lives: `PSA_DATA` if set, otherwise the OS data folder.
pub fn default_data_dir() -> PathBuf {
    data_dir_named("PSA")
}

/// The same rule for a build with its own folder name (`PSA-Live`, #130).
pub fn data_dir_named(name: &str) -> PathBuf {
    if let Ok(p) = std::env::var("PSA_DATA") {
        if !p.is_empty() {
            return PathBuf::from(p);
        }
    }
    dirs::data_dir().unwrap_or_else(|| PathBuf::from(".")).join(name)
}

/// `VACUUM INTO <file>.layout<N>-backup` (then -2, -3...): a whole copy before an upgrade.
fn backup_before_upgrade(conn: &Connection, path: &Path, layout: i64) -> R<PathBuf> {
    let base = format!("{}.layout{layout}-backup", path.display());
    let mut target = PathBuf::from(&base);
    let mut n = 2;
    while target.exists() {
        target = PathBuf::from(format!("{base}-{n}"));
        n += 1;
    }
    conn.execute("VACUUM INTO ?1", [target.display().to_string()]).map_err(|x| format!("Could not back up the data file before upgrading it: {x}"))?;
    Ok(target)
}

pub fn now() -> Ts {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

pub struct Desk {
    conn: Connection,
    /// The company's ticket number look, read from settings on open.
    numbering: TicketNumbering,
    /// The automation rules that led to the change being made now (#76 loop protection); empty
    /// when a person or a connector made it.
    auto_chain: Vec<Id>,
}

type R<T> = Result<T, String>;

fn e(err: rusqlite::Error) -> String {
    // A locked timesheet (#29) refuses time changes in a trigger, whatever path they take.
    if err.to_string().contains("TIMESHEET_LOCKED") {
        return SHEET_LOCKED.to_string();
    }
    // A merged ticket is read-only (#80), whatever path the change takes.
    let text = err.to_string();
    if text.contains("ASSIGNEE_NOT_IN_TEAM") {
        return "That person is not in the ticket's team. Choose someone in the team, or take the ticket out of the team first.".to_string();
    }
    if text.contains("TEAM_RETIRED") {
        return "That team is retired and takes no new tickets.".to_string();
    }
    if text.contains("MEMBER_HOLDS_TICKETS") {
        return "That person holds tickets of the team that are not closed; reassign them first.".to_string();
    }
    if err.to_string().contains("TICKET_MERGED") {
        return "That ticket was merged into another ticket; work on that one.".to_string();
    }
    format!("Storage error: {err}")
}

/// A running SLA clock past its deadline (the deadlines are kept by `recompute_sla`).
fn overdue_sql(now: Ts) -> String {
    format!("(t.response_due_at < {now} OR t.resolution_due_at < {now})")
}

/// The nearer running deadline, as SQL (NULL when no clock runs).
const NEXT_DUE_SQL: &str = "CASE WHEN t.response_due_at IS NULL THEN t.resolution_due_at \
     WHEN t.resolution_due_at IS NULL OR t.response_due_at <= t.resolution_due_at THEN t.response_due_at \
     ELSE t.resolution_due_at END";

pub(crate) fn like_escape(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 2);
    o.push('%');
    for c in s.chars() {
        if matches!(c, '%' | '_' | '\\') {
            o.push('\\');
        }
        o.push(c);
    }
    o.push('%');
    o
}

fn ticket_from_row(r: &Row) -> rusqlite::Result<Ticket> {
    let status: String = r.get("status")?;
    let base = Status::from_key(&status).unwrap_or(Status::Open);
    // Before layout 61 a ticket has no row ids: the built-in row of its fixed value.
    let status_id = r.get::<_, Option<Id>>("status_id").ok().flatten().unwrap_or_else(|| base.builtin_id());
    let priority_id = match r.get::<_, Option<Id>>("priority_id").ok().flatten() {
        Some(p) => p,
        None => Priority::from_key(&r.get::<_, String>("priority")?).unwrap_or(Priority::Normal).builtin_id(),
    };
    Ok(Ticket {
        id: r.get("id")?,
        number: r.get("number")?,
        client_id: r.get("client_id")?,
        contact_id: r.get("contact_id")?,
        title: r.get("title")?,
        status: base,
        status_id,
        priority_id,
        assignee_id: r.get("assignee_id")?,
        created_at: r.get("created_at")?,
        updated_at: r.get("updated_at")?,
        first_response_at: r.get("first_response_at")?,
        board_id: r.get("board_id")?,
        category_id: r.get("category_id")?,
        due_at: r.get("due_at")?,
        reply: ReplyStatus::from_key(&r.get::<_, String>("reply")?).unwrap_or_default(),
        response_due_at: r.get("response_due_at")?,
        resolution_due_at: r.get("resolution_due_at")?,
    })
}

fn chip_of(r: &Row, name: &str, colour: &str, id: Id) -> rusqlite::Result<Chip> {
    Ok(Chip { id, name: r.get(name)?, colour: r.get(colour)? })
}

fn board_from_row(r: &Row) -> rusqlite::Result<Board> {
    let p: Id = match r.get::<_, Option<Id>>("default_priority_id") {
        Ok(Some(i)) => i,
        _ => Priority::from_key(&r.get::<_, String>("default_priority")?).unwrap_or(Priority::Normal).builtin_id(),
    };
    Ok(Board {
        id: r.get("id")?,
        name: r.get("name")?,
        default_tech_id: r.get("default_tech_id")?,
        default_priority_id: p,
        sla_policy_id: r.get("sla_policy_id")?,
        retired: r.get("retired")?,
    })
}

fn calendar_from_row(r: &Row) -> rusqlite::Result<Calendar> {
    let holidays: String = r.get("holidays")?;
    Ok(Calendar {
        id: r.get("id")?,
        name: r.get("name")?,
        time_zone: r.get("time_zone")?,
        week: Calendar::week_from_text(&r.get::<_, String>("week")?),
        holidays: holidays.split(',').map(str::trim).filter(|h| !h.is_empty()).map(str::to_string).collect(),
        retired: r.get("retired")?,
    })
}

fn category_from_row(r: &Row) -> rusqlite::Result<Category> {
    Ok(Category {
        id: r.get("id")?,
        board_id: r.get("board_id")?,
        parent_id: r.get("parent_id")?,
        name: r.get("name")?,
        retired: r.get("retired")?,
    })
}

impl Desk {
    /// Opens (or creates) `psa.db` in `dir`.
    pub fn open_dir(dir: &Path) -> R<Desk> {
        std::fs::create_dir_all(dir).map_err(|x| format!("Cannot create data folder {}: {x}", dir.display()))?;
        Desk::open(&dir.join("psa.db"))
    }

    pub fn open(path: &Path) -> R<Desk> {
        let conn = Connection::open(path).map_err(e)?;
        Desk::init(conn, Some(path))
    }

    /// Rows changed through this desk since it opened. The team server (#28) compares it before
    /// and after a command to know whether the command changed anything: then it tells the
    /// other desktops, and keeps the answer in case the same request is sent again.
    pub fn changes(&self) -> u64 {
        self.conn.total_changes()
    }

    pub fn open_in_memory() -> R<Desk> {
        Desk::init(Connection::open_in_memory().map_err(e)?, None)
    }

    fn init(mut conn: Connection, path: Option<&Path>) -> R<Desk> {
        conn.execute_batch("PRAGMA journal_mode=WAL; PRAGMA synchronous=FULL; PRAGMA foreign_keys=ON;")
            .map_err(e)?;
        let v: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0)).map_err(e)?;
        if v > LAYOUT {
            return Err(format!("This data file is from a newer version (layout {v}). Update the app."));
        }
        if v < LAYOUT {
            // An older file gets a full copy first, named after the layout it had.
            if let (true, Some(p)) = (v > 0, path) {
                backup_before_upgrade(&conn, p, v)?;
            }
            let tx = conn.transaction().map_err(e)?;
            if v == 0 {
                tx.execute_batch(SCHEMA_V1).map_err(e)?;
            }
            for step in &STEPS[(v.max(1) - 1) as usize..] {
                step(&tx).map_err(e)?;
            }
            tx.execute_batch(&format!("PRAGMA user_version={LAYOUT};")).map_err(e)?;
            tx.commit().map_err(e)?;
        }
        let mut d = Desk { conn, numbering: TicketNumbering::default(), auto_chain: vec![] };
        d.numbering = d.read_numbering()?;
        Ok(d)
    }

    fn setting(&self, key: &str) -> R<Option<String>> {
        self.conn
            .query_row("SELECT value FROM settings WHERE key=?1", [key], |r| r.get(0))
            .optional()
            .map_err(e)
    }

    fn read_numbering(&self) -> R<TicketNumbering> {
        let def = TicketNumbering::default();
        let prefix = self.setting("ticket_prefix")?.unwrap_or(def.prefix);
        let digits = self.setting("ticket_digits")?.and_then(|d| d.parse().ok()).unwrap_or(def.digits);
        Ok(TicketNumbering { prefix, digits })
    }

    // ------------------------------------------------------------ ticket numbers

    pub fn numbering(&self) -> &TicketNumbering {
        &self.numbering
    }

    /// The reference people see for a ticket number, in the company's chosen look.
    pub fn reference(&self, number: i64) -> String {
        self.numbering.format(number)
    }

    /// Changes how every reference is shown. The numbers themselves never change or restart.
    pub fn set_numbering(&mut self, n: &TicketNumbering) -> R<()> {
        validate_numbering(n)?;
        let tx = self.conn.transaction().map_err(e)?;
        for (k, v) in [("ticket_prefix", n.prefix.clone()), ("ticket_digits", n.digits.to_string())] {
            tx.execute(
                "INSERT INTO settings(key,value) VALUES(?1,?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
                params![k, v],
            )
            .map_err(e)?;
        }
        tx.commit().map_err(e)?;
        self.numbering = n.clone();
        Ok(())
    }

    /// The number the next ticket will get.
    pub fn next_number(&self) -> R<i64> {
        self.conn.query_row("SELECT COALESCE(MAX(number),0)+1 FROM tickets", [], |r| r.get(0)).map_err(e)
    }

    // ------------------------------------------------------------ people (users, #46)

    /// Adds a person with a username made from the name and no role or password (tests and
    /// older callers; Settings > Users uses `add_user`).
    pub fn add_tech(&self, name: &str) -> R<Id> {
        let n = name.trim();
        if n.is_empty() {
            return Err("Give the tech a name.".into());
        }
        let next: Id = self.conn.query_row("SELECT COALESCE(MAX(id),0)+1 FROM techs", [], |r| r.get(0)).map_err(e)?;
        let base = username_from_name(n, next);
        let mut u = base.clone();
        let mut k = 2;
        while self.conn.query_row("SELECT EXISTS (SELECT 1 FROM techs WHERE username=?1 COLLATE NOCASE)", [&u], |r| r.get::<_, bool>(0)).map_err(e)? {
            u = format!("{base}{k}");
            k += 1;
        }
        self.conn.execute("INSERT INTO techs(name, username) VALUES (?1, ?2)", params![n, u]).map_err(e)?;
        Ok(self.conn.last_insert_rowid())
    }

    /// Active people, by name: who a ticket can be assigned to.
    pub fn techs(&self) -> R<Vec<Tech>> {
        let mut st = self.conn.prepare("SELECT id, name FROM techs WHERE active=1 ORDER BY name").map_err(e)?;
        let rows = st
            .query_map([], |r| Ok(Tech { id: r.get(0)?, name: r.get(1)? }))
            .map_err(e)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(e)?;
        Ok(rows)
    }

    /// Anyone's name, deactivated people too (history keeps their name).
    fn tech_name(&self, id: Option<Id>) -> Option<String> {
        let id = id?;
        self.conn
            .query_row("SELECT name FROM techs WHERE id=?1", [id], |r| r.get(0))
            .optional()
            .ok()
            .flatten()
    }

    // ------------------------------------------------------------ clients

    pub fn add_client(&self, name: &str, phone: &str) -> R<Id> {
        validate_client_name(name)?;
        self.conn
            .execute("INSERT INTO clients(name, phone) VALUES (?1, ?2)", params![name.trim(), phone.trim()])
            .map_err(e)?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn add_contact(&self, client_id: Id, name: &str, email: &str, phone: &str) -> R<Id> {
        if name.trim().is_empty() {
            return Err("Give the contact a name.".into());
        }
        self.client(client_id)?;
        self.conn
            .execute(
                "INSERT INTO contacts(client_id, name, email, phone) VALUES (?1, ?2, ?3, ?4)",
                params![client_id, name.trim(), email.trim(), phone.trim()],
            )
            .map_err(e)?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn update_client(&self, id: Id, name: &str, phone: &str) -> R<()> {
        validate_client_name(name)?;
        self.client(id)?;
        self.conn.execute("UPDATE clients SET name=?2, phone=?3 WHERE id=?1", params![id, name.trim(), phone.trim()]).map_err(e)?;
        Ok(())
    }

    /// A contact stays with its client.
    pub fn update_contact(&self, id: Id, client_id: Id, name: &str, email: &str, phone: &str) -> R<()> {
        if name.trim().is_empty() {
            return Err("Give the contact a name.".into());
        }
        let changed = self
            .conn
            .execute(
                "UPDATE contacts SET name=?3, email=?4, phone=?5 WHERE id=?1 AND client_id=?2",
                params![id, client_id, name.trim(), email.trim(), phone.trim()],
            )
            .map_err(e)?;
        if changed == 0 {
            return Err("That contact is not this client's.".into());
        }
        Ok(())
    }

    pub fn client(&self, id: Id) -> R<Client> {
        self.conn
            .query_row("SELECT id, name, phone, notes FROM clients WHERE id=?1", [id], |r| {
                Ok(Client { id: r.get(0)?, name: r.get(1)?, phone: r.get(2)?, notes: r.get(3)? })
            })
            .optional()
            .map_err(e)?
            .ok_or_else(|| "That client does not exist.".into())
    }

    pub fn list_clients(&self, text: &str) -> R<Vec<ClientRow>> {
        let mut st = self
            .conn
            .prepare(
                "SELECT c.id, c.name, c.phone,
                   (SELECT COUNT(*) FROM contacts k WHERE k.client_id=c.id),
                   (SELECT COUNT(*) FROM tickets t WHERE t.client_id=c.id AND t.status NOT IN ('resolved','closed'))
                 FROM clients c WHERE c.name LIKE ?1 ESCAPE '\\' ORDER BY c.name COLLATE NOCASE",
            )
            .map_err(e)?;
        let rows = st
            .query_map([like_escape(text.trim())], |r| {
                Ok(ClientRow { id: r.get(0)?, name: r.get(1)?, phone: r.get(2)?, contacts: r.get(3)?, open_tickets: r.get(4)? })
            })
            .map_err(e)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(e)?;
        Ok(rows)
    }

    pub fn contacts(&self, client_id: Id) -> R<Vec<Contact>> {
        let mut st = self
            .conn
            .prepare("SELECT id, client_id, name, email, phone FROM contacts WHERE client_id=?1 ORDER BY name COLLATE NOCASE")
            .map_err(e)?;
        let rows = st
            .query_map([client_id], |r| {
                Ok(Contact { id: r.get(0)?, client_id: r.get(1)?, name: r.get(2)?, email: r.get(3)?, phone: r.get(4)? })
            })
            .map_err(e)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(e)?;
        Ok(rows)
    }

    fn contact(&self, id: Id) -> R<Option<Contact>> {
        self.conn
            .query_row("SELECT id, client_id, name, email, phone FROM contacts WHERE id=?1", [id], |r| {
                Ok(Contact { id: r.get(0)?, client_id: r.get(1)?, name: r.get(2)?, email: r.get(3)?, phone: r.get(4)? })
            })
            .optional()
            .map_err(e)
    }

    // ------------------------------------------------------------ boards and categories

    /// Every board, retired ones too, by name. Screens hide the retired ones in pickers.
    pub fn boards(&self) -> R<Vec<Board>> {
        let mut st = self.conn.prepare("SELECT * FROM boards ORDER BY name COLLATE NOCASE").map_err(e)?;
        let rows = st.query_map([], board_from_row).map_err(e)?.collect::<Result<Vec<_>, _>>().map_err(e)?;
        Ok(rows)
    }

    pub fn board(&self, id: Id) -> R<Board> {
        self.conn
            .query_row("SELECT * FROM boards WHERE id=?1", [id], board_from_row)
            .optional()
            .map_err(e)?
            .ok_or_else(|| "That board does not exist.".into())
    }

    /// Every category of every board, top-level first then by name.
    pub fn categories(&self) -> R<Vec<Category>> {
        let mut st = self
            .conn
            .prepare("SELECT * FROM categories ORDER BY board_id, COALESCE(parent_id, id), parent_id IS NOT NULL, name COLLATE NOCASE")
            .map_err(e)?;
        let rows = st.query_map([], category_from_row).map_err(e)?.collect::<Result<Vec<_>, _>>().map_err(e)?;
        Ok(rows)
    }

    fn category(&self, id: Id) -> R<Category> {
        self.conn
            .query_row("SELECT * FROM categories WHERE id=?1", [id], category_from_row)
            .optional()
            .map_err(e)?
            .ok_or_else(|| "That category does not exist.".into())
    }

    fn board_name_taken(&self, name: &str, except: Id) -> R<bool> {
        let n: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM boards WHERE name=?1 COLLATE NOCASE AND id<>?2", params![name.trim(), except], |r| r.get(0))
            .map_err(e)?;
        Ok(n > 0)
    }

    fn check_board_fields(&self, id: Id, name: &str, default_tech_id: Option<Id>) -> R<()> {
        validate_name("board", name)?;
        if self.board_name_taken(name, id)? {
            return Err(format!("There is already a board called {}.", name.trim()));
        }
        if default_tech_id.is_some() && self.tech_name(default_tech_id).is_none() {
            return Err("That tech does not exist.".into());
        }
        Ok(())
    }

    pub fn add_board(&self, name: &str, default_priority_id: Id, default_tech_id: Option<Id>) -> R<Id> {
        self.check_board_fields(0, name, default_tech_id)?;
        self.check_priority_usable(default_priority_id)?;
        self.conn
            .execute(
                "INSERT INTO boards(name, default_priority, default_priority_id, default_tech_id) VALUES (?1,?2,?3,?4)",
                params![name.trim(), priority_text(default_priority_id), default_priority_id, default_tech_id],
            )
            .map_err(e)?;
        Ok(self.conn.last_insert_rowid())
    }

    /// Rename and set the defaults new tickets take.
    pub fn update_board(&self, id: Id, name: &str, default_priority_id: Id, default_tech_id: Option<Id>) -> R<()> {
        let b = self.board(id)?;
        self.check_board_fields(id, name, default_tech_id)?;
        if default_priority_id != b.default_priority_id {
            self.check_priority_usable(default_priority_id)?;
        }
        self.conn
            .execute(
                "UPDATE boards SET name=?2, default_priority=?3, default_priority_id=?4, default_tech_id=?5 WHERE id=?1",
                params![id, name.trim(), priority_text(default_priority_id), default_priority_id, default_tech_id],
            )
            .map_err(e)?;
        Ok(())
    }

    /// Retired boards keep their tickets but take no new ones.
    pub fn set_board_retired(&self, id: Id, retired: bool) -> R<()> {
        let b = self.board(id)?;
        if retired {
            let active = self.boards()?.iter().filter(|x| !x.retired).count();
            validate_retire_board(&b, active)?;
        }
        self.conn.execute("UPDATE boards SET retired=?2 WHERE id=?1", params![id, retired]).map_err(e)?;
        Ok(())
    }

    pub fn add_category(&self, board_id: Id, parent_id: Option<Id>, name: &str) -> R<Id> {
        validate_name("category", name)?;
        validate_board_open(&self.board(board_id)?)?;
        if let Some(pid) = parent_id {
            validate_category_parent(board_id, &self.category(pid)?)?;
        }
        self.check_category_name(board_id, parent_id, name, 0)?;
        self.conn
            .execute("INSERT INTO categories(board_id, parent_id, name) VALUES (?1,?2,?3)", params![board_id, parent_id, name.trim()])
            .map_err(e)?;
        Ok(self.conn.last_insert_rowid())
    }

    fn check_category_name(&self, board_id: Id, parent_id: Option<Id>, name: &str, except: Id) -> R<()> {
        let n: i64 = self
            .conn
            .query_row(
                "SELECT COUNT(*) FROM categories WHERE board_id=?1 AND COALESCE(parent_id,0)=COALESCE(?2,0) AND name=?3 COLLATE NOCASE AND id<>?4",
                params![board_id, parent_id, name.trim(), except],
                |r| r.get(0),
            )
            .map_err(e)?;
        if n > 0 {
            return Err(format!("There is already a category called {} there.", name.trim()));
        }
        Ok(())
    }

    pub fn rename_category(&self, id: Id, name: &str) -> R<()> {
        validate_name("category", name)?;
        let c = self.category(id)?;
        self.check_category_name(c.board_id, c.parent_id, name, id)?;
        self.conn.execute("UPDATE categories SET name=?2 WHERE id=?1", params![id, name.trim()]).map_err(e)?;
        Ok(())
    }

    /// Retired categories stay on old tickets; pickers stop offering them (and their subcategories).
    pub fn set_category_retired(&self, id: Id, retired: bool) -> R<()> {
        self.category(id)?;
        self.conn.execute("UPDATE categories SET retired=?2 WHERE id=?1", params![id, retired]).map_err(e)?;
        Ok(())
    }

    /// Checks a board and category pair for a ticket; returns the board.
    fn check_board_category(&self, board_id: Id, category_id: Option<Id>) -> R<Board> {
        let b = self.board(board_id)?;
        validate_board_open(&b)?;
        if let Some(cid) = category_id {
            let c = self.category(cid)?;
            let parent = match c.parent_id {
                Some(p) => Some(self.category(p)?),
                None => None,
            };
            validate_ticket_category(&b, &c, parent.as_ref())?;
        }
        Ok(b)
    }

    fn first_active_board(&self) -> R<Id> {
        self.conn
            .query_row("SELECT id FROM boards WHERE retired=0 ORDER BY id LIMIT 1", [], |r| r.get(0))
            .optional()
            .map_err(e)?
            .ok_or_else(|| "There is no active board. Add one in Settings.".into())
    }

    /// Moves a ticket to another board and category (or none).
    pub fn set_board(&mut self, ticket_id: Id, board_id: Id, category_id: Option<Id>, now: Ts) -> R<()> {
        let t = self.ticket(ticket_id)?;
        self.check_board_category(board_id, category_id)?;
        let tx = self.conn.transaction().map_err(e)?;
        tx.execute(
            "UPDATE tickets SET board_id=?2, category_id=?3, updated_at=?4 WHERE id=?1",
            params![ticket_id, board_id, category_id, now],
        )
        .map_err(e)?;
        Desk::status_after_board_change(&tx, &t, board_id, now)?;
        recompute_sla(&tx, Some(ticket_id)).map_err(e)?;
        tx.commit().map_err(e)?;
        self.auto_emit(Trigger::TicketUpdated, ticket_id, None, now);
        Ok(())
    }

    fn category_label_of(&self, id: Option<Id>) -> R<Option<String>> {
        let Some(id) = id else { return Ok(None) };
        let c = self.category(id)?;
        let parent = match c.parent_id {
            Some(p) => Some(self.category(p)?),
            None => None,
        };
        Ok(Some(category_label(&c, parent.as_ref())))
    }

    // ------------------------------------------------------------ calendars

    pub fn calendars(&self) -> R<Vec<Calendar>> {
        let mut st = self.conn.prepare("SELECT * FROM calendars ORDER BY id").map_err(e)?;
        let rows = st.query_map([], calendar_from_row).map_err(e)?.collect::<Result<Vec<_>, _>>().map_err(e)?;
        Ok(rows)
    }

    pub fn calendar(&self, id: Id) -> R<Calendar> {
        self.conn
            .query_row("SELECT * FROM calendars WHERE id=?1", [id], calendar_from_row)
            .optional()
            .map_err(e)?
            .ok_or_else(|| "That calendar does not exist.".into())
    }

    fn check_calendar(&self, c: &Calendar) -> R<()> {
        validate_calendar(c)?;
        let n: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM calendars WHERE name=?1 COLLATE NOCASE AND id<>?2", params![c.name.trim(), c.id], |r| r.get(0))
            .map_err(e)?;
        if n > 0 {
            return Err(format!("There is already a calendar called {}.", c.name.trim()));
        }
        Ok(())
    }

    fn holidays_text(c: &Calendar) -> String {
        let mut h: Vec<String> = c.holidays.iter().map(|x| x.trim().to_string()).collect();
        h.sort();
        h.dedup();
        h.join(",")
    }

    /// Adds a calendar (its `id` is ignored).
    pub fn add_calendar(&self, c: &Calendar) -> R<Id> {
        self.check_calendar(&Calendar { id: 0, ..c.clone() })?;
        self.conn
            .execute(
                "INSERT INTO calendars(name, time_zone, week, holidays) VALUES (?1,?2,?3,?4)",
                params![c.name.trim(), c.time_zone.trim(), c.week_to_text(), Desk::holidays_text(c)],
            )
            .map_err(e)?;
        Ok(self.conn.last_insert_rowid())
    }

    /// Saves name, zone, hours and holidays. SLA deadlines are worked out again by #11.
    pub fn update_calendar(&mut self, c: &Calendar) -> R<()> {
        self.calendar(c.id)?;
        self.check_calendar(c)?;
        self.conn
            .execute(
                "UPDATE calendars SET name=?2, time_zone=?3, week=?4, holidays=?5 WHERE id=?1",
                params![c.id, c.name.trim(), c.time_zone.trim(), c.week_to_text(), Desk::holidays_text(c)],
            )
            .map_err(e)?;
        self.calendar_changed()
    }

    pub fn set_calendar_retired(&self, id: Id, retired: bool) -> R<()> {
        let c = self.calendar(id)?;
        if retired {
            let users: Vec<String> = self.sla_policies()?.into_iter().filter(|p| !p.retired && p.calendar_id == id).map(|p| p.name).collect();
            if !users.is_empty() {
                return Err(format!("{} is used by the {} SLA policy. Give the policy another calendar first.", c.name, users.join(", ")));
            }
        }
        self.conn.execute("UPDATE calendars SET retired=?2 WHERE id=?1", params![id, retired]).map_err(e)?;
        Ok(())
    }

    /// A calendar's hours moved every deadline counted in it.
    fn calendar_changed(&mut self) -> R<()> {
        let tx = self.conn.transaction().map_err(e)?;
        recompute_sla(&tx, None).map_err(e)?;
        tx.commit().map_err(e)
    }

    // ------------------------------------------------------------ SLA policies

    pub fn sla_policies(&self) -> R<Vec<SlaPolicy>> {
        let ids: Vec<Id> = {
            let mut st = self.conn.prepare("SELECT id FROM sla_policies ORDER BY id").map_err(e)?;
            let v = st.query_map([], |r| r.get(0)).map_err(e)?.collect::<Result<Vec<_>, _>>().map_err(e)?;
            v
        };
        ids.into_iter().map(|id| self.sla_policy(id)).collect()
    }

    pub fn sla_policy(&self, id: Id) -> R<SlaPolicy> {
        policy_from_rows(&self.conn, id).map_err(e)?.ok_or_else(|| "That SLA policy does not exist.".into())
    }

    pub fn default_policy(&self) -> R<Id> {
        default_policy_id(&self.conn).map_err(e)
    }

    fn check_policy(&self, p: &SlaPolicy) -> R<()> {
        validate_policy(p, &self.priority_defs()?)?;
        let n: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM sla_policies WHERE name=?1 COLLATE NOCASE AND id<>?2", params![p.name.trim(), p.id], |r| r.get(0))
            .map_err(e)?;
        if n > 0 {
            return Err(format!("There is already a policy called {}.", p.name.trim()));
        }
        let cal = self.calendar(p.calendar_id)?;
        if cal.retired {
            return Err(format!("The {} calendar is retired. Choose another.", cal.name));
        }
        Ok(())
    }

    fn write_targets(tx: &rusqlite::Transaction, p: &SlaPolicy, id: Id) -> R<()> {
        tx.execute("DELETE FROM sla_targets WHERE policy_id=?1", [id]).map_err(e)?;
        for t in &p.targets {
            tx.execute(
                "INSERT INTO sla_targets(policy_id, priority_id, response_min, resolution_min) VALUES (?1,?2,?3,?4)",
                params![id, t.priority_id, t.response_min, t.resolution_min],
            )
            .map_err(e)?;
        }
        Ok(())
    }

    /// Adds a policy (its `id` is ignored).
    pub fn add_policy(&mut self, p: &SlaPolicy) -> R<Id> {
        self.check_policy(&SlaPolicy { id: 0, ..p.clone() })?;
        let tx = self.conn.transaction().map_err(e)?;
        tx.execute("INSERT INTO sla_policies(name, calendar_id) VALUES (?1,?2)", params![p.name.trim(), p.calendar_id]).map_err(e)?;
        let id = tx.last_insert_rowid();
        Desk::write_targets(&tx, p, id)?;
        tx.commit().map_err(e)?;
        Ok(id)
    }

    /// Saves name, calendar and targets, and moves every running deadline to match.
    pub fn update_policy(&mut self, p: &SlaPolicy) -> R<()> {
        self.sla_policy(p.id)?;
        self.check_policy(p)?;
        let tx = self.conn.transaction().map_err(e)?;
        tx.execute("UPDATE sla_policies SET name=?2, calendar_id=?3 WHERE id=?1", params![p.id, p.name.trim(), p.calendar_id]).map_err(e)?;
        Desk::write_targets(&tx, p, p.id)?;
        recompute_sla(&tx, None).map_err(e)?;
        tx.commit().map_err(e)
    }

    /// The default policy and the boards' policies cannot be retired.
    pub fn set_policy_retired(&self, id: Id, retired: bool) -> R<()> {
        let p = self.sla_policy(id)?;
        if retired {
            if self.default_policy()? == id {
                return Err(format!("{} is the company default. Choose another default first.", p.name));
            }
            let boards: Vec<String> = self.boards()?.into_iter().filter(|b| !b.retired && b.sla_policy_id == Some(id)).map(|b| b.name).collect();
            if !boards.is_empty() {
                return Err(format!("{} is used by the {} board. Give the board another policy first.", p.name, boards.join(", ")));
            }
        }
        self.conn.execute("UPDATE sla_policies SET retired=?2 WHERE id=?1", params![id, retired]).map_err(e)?;
        Ok(())
    }

    fn check_policy_usable(&self, id: Id) -> R<()> {
        let p = self.sla_policy(id)?;
        if p.retired {
            return Err(format!("The {} policy is retired. Choose another.", p.name));
        }
        Ok(())
    }

    /// The policy for tickets whose board has none (and, later, no contract).
    pub fn set_default_policy(&mut self, id: Id) -> R<()> {
        self.check_policy_usable(id)?;
        let tx = self.conn.transaction().map_err(e)?;
        tx.execute(
            "INSERT INTO settings(key,value) VALUES('default_sla_policy',?1) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
            [id.to_string()],
        )
        .map_err(e)?;
        recompute_sla(&tx, None).map_err(e)?;
        tx.commit().map_err(e)
    }

    /// A board's own policy, or None for the company default.
    pub fn set_board_policy(&mut self, board_id: Id, policy: Option<Id>) -> R<()> {
        self.board(board_id)?;
        if let Some(p) = policy {
            self.check_policy_usable(p)?;
        }
        let tx = self.conn.transaction().map_err(e)?;
        tx.execute("UPDATE boards SET sla_policy_id=?2 WHERE id=?1", params![board_id, policy]).map_err(e)?;
        recompute_sla(&tx, None).map_err(e)?;
        tx.commit().map_err(e)
    }

    // ------------------------------------------------------------ tickets

    pub fn ticket(&self, id: Id) -> R<Ticket> {
        self.conn
            .query_row("SELECT * FROM tickets WHERE id=?1", [id], ticket_from_row)
            .optional()
            .map_err(e)?
            .ok_or_else(|| "That ticket does not exist.".into())
    }

    pub fn create_ticket(&mut self, t: &NewTicket, by: Option<Id>, now: Ts) -> R<Id> {
        self.as_actor(by, |d| d.create_ticket_inner(t, by, now))
    }

    fn create_ticket_inner(&mut self, t: &NewTicket, by: Option<Id>, now: Ts) -> R<Id> {
        validate_new_ticket(t)?;
        self.client(t.client_id)?;
        if let Some(cid) = t.contact_id {
            match self.contact(cid)? {
                Some(c) if c.client_id == t.client_id => {}
                _ => return Err("That contact does not belong to the chosen client.".into()),
            }
        }
        if matches!(t.assign, Assign::Tech(id) if self.tech_name(Some(id)).is_none()) {
            return Err("That tech does not exist.".into());
        }
        let board_id = match t.board_id {
            Some(b) => b,
            None => self.first_active_board()?,
        };
        let board = self.check_board_category(board_id, t.category_id)?;
        let (pid, assignee) = board_defaults(t, &board);
        let p = self.priority_def(pid)?;
        if p.retired && t.priority_id.is_some() {
            return Err(format!("The priority {} is retired.", p.name));
        }
        // A new ticket starts in the New row, or the board's first open row when New is retired.
        let all = self.status_defs()?;
        let start = all
            .iter()
            .find(|s| s.id == Status::New.builtin_id() && !s.retired && status_on_board(s, board_id))
            .cloned()
            .or_else(|| first_of_kind(&all, board_id, StatusKind::Open))
            .ok_or("This board has no active open status.")?;
        let tx = self.conn.transaction().map_err(e)?;
        let number: i64 = tx.query_row("SELECT COALESCE(MAX(number),0)+1 FROM tickets", [], |r| r.get(0)).map_err(e)?;
        tx.execute(
            "INSERT INTO tickets(number, client_id, contact_id, title, status, status_id, priority, priority_id, prio_rank, assignee_id, created_at, updated_at, board_id, category_id)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?11,?12,?13)",
            params![number, t.client_id, t.contact_id, t.title.trim(), start.base.key(), start.id, priority_text(pid), pid, priority_rank(p.position), assignee, now, board_id, t.category_id],
        )
        .map_err(e)?;
        let id = tx.last_insert_rowid();
        if !t.description.trim().is_empty() {
            tx.execute(
                "INSERT INTO notes(ticket_id, author_id, body, internal, at) VALUES (?1,?2,?3,0,?4)",
                params![id, by, t.description.trim(), now],
            )
            .map_err(e)?;
        }
        recompute_sla(&tx, Some(id)).map_err(e)?;
        tx.commit().map_err(e)?;
        self.auto_emit(Trigger::TicketCreated, id, None, now);
        Ok(id)
    }

    /// A tech's note. A public one is a reply to the client: it is the first response and
    /// hands the ticket to the client (reply status "waiting on client").
    pub fn add_note(&mut self, ticket_id: Id, by: Option<Id>, body: &str, internal: bool, now: Ts) -> R<()> {
        let from = if internal { NoteFrom::TechInternal } else { NoteFrom::TechPublic };
        self.note(ticket_id, by, body, from, now)
    }

    /// The client's reply, typed in for them (email intake later). Hands the ticket back to us.
    pub fn add_client_reply(&mut self, ticket_id: Id, body: &str, now: Ts) -> R<()> {
        self.note(ticket_id, None, body, NoteFrom::Client, now)
    }

    fn note(&mut self, ticket_id: Id, by: Option<Id>, body: &str, from: NoteFrom, now: Ts) -> R<()> {
        validate_note(body)?;
        let t = self.ticket(ticket_id)?;
        let tx = self.conn.transaction().map_err(e)?;
        note_in(&tx, &t, by, body, from, None, now)?;
        tx.commit().map_err(e)?;
        if from == NoteFrom::Client {
            self.auto_emit(Trigger::ReplyReceived, ticket_id, None, now);
        }
        Ok(())
    }

    /// Sets who answers next by hand (a phone call, a reply that came another way).
    pub fn set_reply(&mut self, ticket_id: Id, to: ReplyStatus, by: Option<Id>, now: Ts) -> R<()> {
        let t = self.ticket(ticket_id)?;
        if t.reply == to {
            return Err(format!("The ticket is already {}.", to.label().to_lowercase()));
        }
        let tx = self.conn.transaction().map_err(e)?;
        change_reply(&tx, &t, to, by, now)?;
        tx.execute("UPDATE tickets SET updated_at=?2 WHERE id=?1", params![ticket_id, now]).map_err(e)?;
        recompute_sla(&tx, Some(ticket_id)).map_err(e)?;
        tx.commit().map_err(e)
    }

    fn reply_changes(&self, ticket_id: Id) -> R<Vec<ReplyChange>> {
        let mut st = self
            .conn
            .prepare("SELECT id, ticket_id, by_id, from_reply, to_reply, at FROM reply_changes WHERE ticket_id=?1 ORDER BY at, id")
            .map_err(e)?;
        let rows = st
            .query_map([ticket_id], |r| {
                Ok(ReplyChange {
                    id: r.get(0)?,
                    ticket_id: r.get(1)?,
                    by_id: r.get(2)?,
                    from: ReplyStatus::from_key(&r.get::<_, String>(3)?).unwrap_or_default(),
                    to: ReplyStatus::from_key(&r.get::<_, String>(4)?).unwrap_or_default(),
                    at: r.get(5)?,
                })
            })
            .map_err(e)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(e)?;
        Ok(rows)
    }

    /// Moves a ticket to a built-in status (the first version's call; the screens use
    /// `move_to_status` with a status row of the board).
    pub fn move_status(&mut self, ticket_id: Id, to: Status, by: Option<Id>, now: Ts) -> R<()> {
        self.move_to_status(ticket_id, to.builtin_id(), by, now)
    }

    /// A satisfaction survey for a newly resolved ticket (#42); it never undoes the status change.
    pub(crate) fn survey_after_resolve(&mut self, ticket_id: Id, now: Ts) {
        if let Err(why) = self.maybe_survey(ticket_id, now) {
            eprintln!("survey for ticket {ticket_id} not sent: {why}");
        }
    }

    /// One step: a public closing note, then Resolved and Closed as two ordinary status
    /// changes (only Closed when already resolved). All or nothing.
    pub fn resolve_and_close(&mut self, ticket_id: Id, by: Option<Id>, note: &str, now: Ts) -> R<()> {
        let t = self.ticket(ticket_id)?;
        let all = self.status_defs()?;
        let from = all.iter().find(|s| s.id == t.status_id).cloned().ok_or("That ticket's status does not exist.")?;
        let steps = resolve_close_rows(&all, t.board_id, &from)?;
        validate_closing_note(note)?;
        self.children_allow(ticket_id, Status::Resolved)?;
        let tx = self.conn.transaction().map_err(e)?;
        tx.execute(
            "INSERT INTO notes(ticket_id, author_id, body, internal, at) VALUES (?1,?2,?3,0,?4)",
            params![ticket_id, by, note.trim(), now],
        )
        .map_err(e)?;
        if let Some(to) = reply_after_note(NoteFrom::TechPublic) {
            change_reply(&tx, &t, to, by, now)?;
        }
        let mut cur = from.clone();
        for to in &steps {
            validate_status_move(&cur, to)?;
            tx.execute(
                "INSERT INTO status_changes(ticket_id, by_id, from_status, to_status, at, from_status_id, to_status_id) VALUES (?1,?2,?3,?4,?5,?6,?7)",
                params![ticket_id, by, cur.base.key(), to.base.key(), now, cur.id, to.id],
            )
            .map_err(e)?;
            cur = to.clone();
        }
        let first = t.first_response_at.or(Some(now));
        tx.execute(
            "UPDATE tickets SET status=?2, status_id=?3, updated_at=?4, first_response_at=?5 WHERE id=?1",
            params![ticket_id, cur.base.key(), cur.id, now, first],
        )
        .map_err(e)?;
        recompute_sla(&tx, Some(ticket_id)).map_err(e)?;
        tx.commit().map_err(e)?;
        if from.kind != StatusKind::Resolved {
            self.survey_after_resolve(ticket_id, now);
        }
        self.auto_emit(Trigger::StatusChanged, ticket_id, Some(from.id), now);
        Ok(())
    }

    pub fn assign(&mut self, ticket_id: Id, assignee: Option<Id>, now: Ts) -> R<()> {
        self.assign_by(ticket_id, assignee, None, now)
    }

    /// Assigns the ticket (or unassigns it); the history (#93) records `by` as who did it.
    pub fn assign_by(&mut self, ticket_id: Id, assignee: Option<Id>, by: Option<Id>, now: Ts) -> R<()> {
        self.ticket(ticket_id)?;
        if assignee.is_some() && self.tech_name(assignee).is_none() {
            return Err("That tech does not exist.".into());
        }
        if let Some(why) = self.assignee_team_refusal(ticket_id, assignee)? {
            return Err(why);
        }
        self.as_actor(by, |d| d.conn.execute("UPDATE tickets SET assignee_id=?2, updated_at=?3 WHERE id=?1", params![ticket_id, assignee, now]).map_err(e))?;
        self.auto_emit(Trigger::TicketUpdated, ticket_id, None, now);
        Ok(())
    }

    pub fn set_priority(&mut self, ticket_id: Id, priority_id: Id, now: Ts) -> R<()> {
        let t = self.ticket(ticket_id)?;
        let p = self.priority_def(priority_id)?;
        if p.retired && t.priority_id != priority_id {
            return Err(format!("The priority {} is retired.", p.name));
        }
        self.conn
            .execute(
                "UPDATE tickets SET priority=?2, priority_id=?3, prio_rank=?4, updated_at=?5 WHERE id=?1",
                params![ticket_id, priority_text(priority_id), priority_id, priority_rank(p.position), now],
            )
            .map_err(e)?;
        recompute_sla(&self.conn, Some(ticket_id)).map_err(e)?;
        self.auto_emit(Trigger::TicketUpdated, ticket_id, None, now);
        Ok(())
    }

    // ------------------------------------------------------------ due date and tags

    pub fn set_due(&mut self, ticket_id: Id, due: Option<Ts>, now: Ts) -> R<()> {
        let t = self.ticket(ticket_id)?;
        validate_due(&t, due)?;
        self.conn
            .execute("UPDATE tickets SET due_at=?2, updated_at=?3 WHERE id=?1", params![ticket_id, due, now])
            .map_err(e)?;
        Ok(())
    }

    /// Adds a tag (normalized); adding one the ticket already has changes nothing.
    pub fn add_tag(&mut self, ticket_id: Id, tag: &str, now: Ts) -> R<String> {
        self.ticket(ticket_id)?;
        let tag = normalize_tag(tag)?;
        let n = self
            .conn
            .execute("INSERT OR IGNORE INTO ticket_tags(ticket_id, tag) VALUES (?1,?2)", params![ticket_id, tag])
            .map_err(e)?;
        if n > 0 {
            self.conn.execute("UPDATE tickets SET updated_at=?2 WHERE id=?1", params![ticket_id, now]).map_err(e)?;
        }
        Ok(tag)
    }

    pub fn remove_tag(&mut self, ticket_id: Id, tag: &str, now: Ts) -> R<()> {
        self.ticket(ticket_id)?;
        let tag = normalize_tag(tag)?;
        let n = self.conn.execute("DELETE FROM ticket_tags WHERE ticket_id=?1 AND tag=?2", params![ticket_id, tag]).map_err(e)?;
        if n == 0 {
            return Err(format!("The ticket has no tag {tag}."));
        }
        self.conn.execute("UPDATE tickets SET updated_at=?2 WHERE id=?1", params![ticket_id, now]).map_err(e)?;
        Ok(())
    }

    pub fn tags_of(&self, ticket_id: Id) -> R<Vec<String>> {
        let mut st = self.conn.prepare("SELECT tag FROM ticket_tags WHERE ticket_id=?1 ORDER BY tag").map_err(e)?;
        let rows = st.query_map([ticket_id], |r| r.get(0)).map_err(e)?.collect::<Result<Vec<_>, _>>().map_err(e)?;
        Ok(rows)
    }

    /// Every tag in use, with its count of active tickets, by name.
    pub fn all_tags(&self) -> R<Vec<TagCount>> {
        let mut st = self
            .conn
            .prepare(
                "SELECT g.tag, SUM(t.status NOT IN ('resolved','closed')) FROM ticket_tags g JOIN tickets t ON t.id=g.ticket_id
                 GROUP BY g.tag ORDER BY g.tag",
            )
            .map_err(e)?;
        let rows = st
            .query_map([], |r| Ok(TagCount { tag: r.get(0)?, tickets: r.get(1)? }))
            .map_err(e)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(e)?;
        Ok(rows)
    }

    // ------------------------------------------------------------ time

    pub fn running_timer(&self, tech_id: Id) -> R<Option<TimeEntry>> {
        self.conn
            .query_row(
                &format!("SELECT {TIME_COLS} FROM time_entries WHERE tech_id=?1 AND ended_at IS NULL"),
                [tech_id],
                time_from_row,
            )
            .optional()
            .map_err(e)
    }

    /// Starts a timer of a work type (billable by the type's default; Stop can change it).
    /// A tech has one running timer: starting a new one stops the old one first (it keeps
    /// its time). Returns the reference of the ticket that was stopped, if any.
    pub fn start_timer(&mut self, ticket_id: Id, tech_id: Id, work_type_id: Option<Id>, now: Ts) -> R<Option<String>> {
        let t = self.ticket(ticket_id)?;
        if !t.status.is_active() {
            return Err("Reopen the ticket before logging time on it.".into());
        }
        if self.tech_name(Some(tech_id)).is_none() {
            return Err("Choose who you are before starting a timer.".into());
        }
        let wt = self.work_type_opt(work_type_id)?;
        let wt = check_work_type(wt.as_ref())?.clone();
        let mut stopped = None;
        if let Some(r) = self.running_timer(tech_id)? {
            if r.ticket_id == ticket_id {
                return Err("Your timer is already running on this ticket.".into());
            }
            self.stop_timer(tech_id, now, None, None)?;
            stopped = Some(self.reference(self.ticket(r.ticket_id)?.number));
        }
        self.conn
            .execute(
                "INSERT INTO time_entries(ticket_id, tech_id, started_at, billable, work_type_id) VALUES (?1,?2,?3,?4,?5)",
                params![ticket_id, tech_id, now, entry_billable(&wt, None), wt.id],
            )
            .map_err(e)?;
        Ok(stopped)
    }

    pub fn stop_timer(&mut self, tech_id: Id, now: Ts, note: Option<&str>, billable: Option<bool>) -> R<TimeEntry> {
        self.stop_timer_in(tech_id, now, note, billable, true)
    }

    /// Stops the timer, applying the time rules (#84): the entry holds the billed minutes (its
    /// start moves earlier) and keeps what was worked. `enforce_note` is false when somebody
    /// else stops it (their stop note is the record).
    pub(crate) fn stop_timer_in(&mut self, tech_id: Id, now: Ts, note: Option<&str>, billable: Option<bool>, enforce_note: bool) -> R<TimeEntry> {
        let r = self.running_timer(tech_id)?.ok_or("No timer is running.")?;
        let end = now.max(r.started_at);
        let worked = (end - r.started_at + 59) / 60;
        let note_text = note.map(str::trim).filter(|n| !n.is_empty()).map(String::from).unwrap_or_else(|| r.note.clone());
        let a = self.adjust_entry(r.ticket_id, tech_id, r.work_type_id, None, worked, end, &note_text, Some(r.id), enforce_note)?;
        let changed = a.adj.billed != worked;
        let start = if changed { end - a.adj.billed * 60 } else { r.started_at };
        self.conn
            .execute(
                "UPDATE time_entries SET started_at=?5, ended_at=?2, note=COALESCE(?3, note), billable=COALESCE(?4, billable), actual_minutes=?6 WHERE id=?1",
                params![r.id, end, note.map(str::trim), billable, start, changed.then_some(worked)],
            )
            .map_err(e)?;
        self.conn
            .execute("UPDATE tickets SET updated_at=?2 WHERE id=?1", params![r.ticket_id, now])
            .map_err(e)?;
        Ok(TimeEntry { started_at: start, ended_at: Some(end), ..r })
    }

    /// Time typed in after the fact ("45 minutes on the phone"). `billable` None takes the
    /// work type's default.
    #[allow(clippy::too_many_arguments)]
    pub fn log_time(&mut self, ticket_id: Id, tech_id: Id, minutes: i64, billable: Option<bool>, note: &str, work_type_id: Option<Id>, now: Ts) -> R<()> {
        self.ticket(ticket_id)?;
        if self.tech_name(Some(tech_id)).is_none() {
            return Err("Choose who you are before logging time.".into());
        }
        if !(1..=24 * 60).contains(&minutes) {
            return Err("Enter between 1 minute and 24 hours.".into());
        }
        let wt = self.work_type_opt(work_type_id)?;
        let wt = check_work_type(wt.as_ref())?.clone();
        // The time rules (#84): rounding, minimums and a required note.
        let a = self.adjust_entry(ticket_id, tech_id, Some(wt.id), None, minutes, now, note, None, true)?;
        self.conn
            .execute(
                "INSERT INTO time_entries(ticket_id, tech_id, started_at, ended_at, billable, note, work_type_id, actual_minutes) VALUES (?1,?2,?3,?4,?5,?6,?7,?8)",
                params![ticket_id, tech_id, now - a.adj.billed * 60, now, entry_billable(&wt, billable), note.trim(), wt.id, (a.adj.billed != minutes).then_some(minutes)],
            )
            .map_err(e)?;
        self.conn.execute("UPDATE tickets SET updated_at=?2 WHERE id=?1", params![ticket_id, now]).map_err(e)?;
        Ok(())
    }

    // ------------------------------------------------------------ work types

    pub fn work_types(&self) -> R<Vec<WorkType>> {
        let mut st = self.conn.prepare("SELECT id, name, billable, retired FROM work_types ORDER BY name COLLATE NOCASE").map_err(e)?;
        let rows = st
            .query_map([], |r| Ok(WorkType { id: r.get(0)?, name: r.get(1)?, billable: r.get(2)?, retired: r.get(3)? }))
            .map_err(e)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(e)?;
        Ok(rows)
    }

    pub(crate) fn work_type_opt(&self, id: Option<Id>) -> R<Option<WorkType>> {
        let Some(id) = id else { return Ok(None) };
        let w = self.work_types()?.into_iter().find(|w| w.id == id);
        w.map(Some).ok_or_else(|| "That work type does not exist.".to_string())
    }

    fn check_work_type_name(&self, name: &str, except: Id) -> R<()> {
        validate_name("work type", name)?;
        let n: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM work_types WHERE name=?1 COLLATE NOCASE AND id<>?2", params![name.trim(), except], |r| r.get(0))
            .map_err(e)?;
        if n > 0 {
            return Err(format!("There is already a work type called {}.", name.trim()));
        }
        Ok(())
    }

    pub fn add_work_type(&self, name: &str, billable: bool) -> R<Id> {
        self.check_work_type_name(name, 0)?;
        self.conn.execute("INSERT INTO work_types(name, billable) VALUES (?1,?2)", params![name.trim(), billable]).map_err(e)?;
        Ok(self.conn.last_insert_rowid())
    }

    /// Rename or change the billable default. Time already logged keeps its own billable flag.
    pub fn update_work_type(&self, id: Id, name: &str, billable: bool) -> R<()> {
        self.work_type_opt(Some(id))?;
        self.check_work_type_name(name, id)?;
        self.conn.execute("UPDATE work_types SET name=?2, billable=?3 WHERE id=?1", params![id, name.trim(), billable]).map_err(e)?;
        Ok(())
    }

    /// Retired types stay on old entries but are not offered for new time. One must stay active.
    pub fn set_work_type_retired(&self, id: Id, retired: bool) -> R<()> {
        self.work_type_opt(Some(id))?;
        if retired && self.work_types()?.iter().filter(|w| !w.retired && w.id != id).count() == 0 {
            return Err("This is the only active work type. Add another before retiring it.".into());
        }
        self.conn.execute("UPDATE work_types SET retired=?2 WHERE id=?1", params![id, retired]).map_err(e)?;
        Ok(())
    }

    // ------------------------------------------------------------ queue

    fn where_clause(&self, f: &TicketFilter, now: Ts) -> R<(String, Vec<rusqlite::types::Value>)> {
        use rusqlite::types::Value;
        let mut w = vec!["1=1".to_string()];
        let mut p: Vec<Value> = vec![];
        let by_ref = self.numbering.parse(&f.text);
        // A ticket number finds that ticket whatever its status.
        if by_ref.is_some() || f.set.is_some_and(TicketSet::any_status) && f.status_ids.is_empty() {
        } else if f.status_ids.is_empty() {
            if f.set.is_some_and(TicketSet::finished) {
                w.push("t.status IN ('resolved','closed')".into());
            } else {
                w.push("t.status NOT IN ('resolved','closed')".into());
            }
        } else {
            let qs: Vec<String> = f.status_ids.iter().map(|s| s.to_string()).collect();
            w.push(format!("t.status_id IN ({})", qs.join(",")));
        }
        if let Some(set) = f.set {
            w.push(self.set_condition(set, now)?);
        }
        if let Some(pr) = f.priority_id {
            p.push(Value::Integer(pr));
            w.push(format!("t.priority_id=?{}", p.len()));
        }
        if let Some(c) = f.client_id {
            p.push(Value::Integer(c));
            w.push(format!("t.client_id=?{}", p.len()));
        }
        if let Some(b) = f.board_id {
            p.push(Value::Integer(b));
            w.push(format!("t.board_id=?{}", p.len()));
        }
        if let Some(c) = f.category_id {
            p.push(Value::Integer(c));
            let n = p.len();
            w.push(format!("(t.category_id=?{n} OR t.category_id IN (SELECT id FROM categories WHERE parent_id=?{n}))"));
        }
        if let Some(tag) = &f.tag {
            p.push(Value::Text(normalize_tag(tag).unwrap_or_default()));
            w.push(format!("t.id IN (SELECT ticket_id FROM ticket_tags WHERE tag=?{})", p.len()));
        }
        match &f.team {
            Some(TeamSel::Team(id)) => {
                p.push(Value::Integer(*id));
                w.push(format!("t.team_id=?{}", p.len()));
            }
            Some(TeamSel::Teams(ids)) if ids.is_empty() => w.push("0".into()),
            Some(TeamSel::Teams(ids)) => w.push(format!("t.team_id IN ({})", ids.iter().map(|i| i.to_string()).collect::<Vec<_>>().join(","))),
            Some(TeamSel::NoTeam) => w.push("t.team_id IS NULL".into()),
            None => {}
        }
        if let Some(who) = f.watching {
            p.push(Value::Integer(who));
            w.push(format!("t.id IN (SELECT ticket_id FROM ticket_watchers WHERE tech_id=?{})", p.len()));
        }
        match f.assignee {
            Some(Some(a)) => {
                p.push(Value::Integer(a));
                w.push(format!("t.assignee_id=?{}", p.len()));
            }
            Some(None) => w.push("t.assignee_id IS NULL".into()),
            None => {}
        }
        let text = f.text.trim();
        if !text.is_empty() {
            p.push(Value::Text(like_escape(text)));
            let n = p.len();
            let mut cond = format!("(t.title LIKE ?{n} ESCAPE '\\' OR c.name LIKE ?{n} ESCAPE '\\'");
            if let Some(v) = by_ref {
                p.push(Value::Integer(v));
                cond.push_str(&format!(" OR t.number=?{}", p.len()));
            }
            cond.push(')');
            w.push(cond);
        }
        Ok((w.join(" AND "), p))
    }

    pub fn list_tickets(&self, f: &TicketFilter, sort: Sort, offset: i64, limit: i64, now: Ts) -> R<Page<TicketRow>> {
        let (wh, params) = self.where_clause(f, now)?;
        let dir = if sort.descending { "DESC" } else { "ASC" };
        let order = match sort.column {
            SortColumn::Queue => format!("t.prio_rank {}, t.created_at {}", if sort.descending { "ASC" } else { "DESC" }, dir),
            SortColumn::Number => format!("t.number {dir}"),
            SortColumn::Client => format!("c.name COLLATE NOCASE {dir}"),
            SortColumn::Title => format!("t.title COLLATE NOCASE {dir}"),
            // The statuses' own order (#77), not alphabetical.
            SortColumn::Status => format!("(SELECT s.position FROM ticket_statuses s WHERE s.id=t.status_id) {dir}"),
            SortColumn::Priority => format!("t.prio_rank {dir}"),
            SortColumn::Assignee => format!("(a.name IS NULL) {dir}, a.name COLLATE NOCASE {dir}"),
            SortColumn::Updated => format!("t.updated_at {dir}"),
            SortColumn::Age => format!("t.created_at {}", if sort.descending { "ASC" } else { "DESC" }),
            SortColumn::Sla => format!("(due IS NULL) ASC, due {dir}"),
            SortColumn::Logged => format!("mins {dir}"),
            SortColumn::Board => format!("b.name COLLATE NOCASE {dir}"),
            SortColumn::Due => format!("(t.due_at IS NULL) ASC, t.due_at {dir}"),
            SortColumn::Reply => format!("(t.reply='waiting_on_client') {dir}"),
            SortColumn::Waiting => format!("{} {dir}", dashboard::WAITING_SINCE_SQL),
            SortColumn::Charges => format!("charges_total {dir}"),
            // Worked out below: the billing status is not a column.
            SortColumn::Billing => String::new(),
            SortColumn::Team => format!("((SELECT tm.name FROM teams tm WHERE tm.id=t.team_id) IS NULL) ASC, (SELECT tm.name FROM teams tm WHERE tm.id=t.team_id) COLLATE NOCASE {dir}"),
        };
        let due = NEXT_DUE_SQL;
        let from = "FROM tickets t JOIN clients c ON c.id=t.client_id LEFT JOIN techs a ON a.id=t.assignee_id JOIN boards b ON b.id=t.board_id JOIN ticket_statuses ts ON ts.id=t.status_id JOIN ticket_priorities tp ON tp.id=t.priority_id";
        let total: i64 = self
            .conn
            .query_row(&format!("SELECT COUNT(*) {from} WHERE {wh}"), rusqlite::params_from_iter(params.iter()), |r| r.get(0))
            .map_err(e)?;
        let cov = charges::coverage(&self.conn, None, now)?;
        let uncharged = &cov.uncharged;
        let status_of = |counts: &std::collections::HashMap<Id, TicketChargeCounts>, id: Id| {
            let mut c = counts.get(&id).copied().unwrap_or_default();
            c.uncharged_entries = uncharged.get(&id).map(|v| v.len() as i64).unwrap_or(0);
            c.covered += cov.covered.get(&id).copied().unwrap_or(0);
            ticket_billing_status(&c)
        };
        // Billing (#66): every matching ticket's status, ordered by its rank then number; the
        // page is that order's slice.
        let (wh, params, order, offset_sql) = if sort.column == SortColumn::Billing {
            let mut st = self.conn.prepare(&format!("SELECT t.id, t.number {from} WHERE {wh}")).map_err(e)?;
            let all: Vec<(Id, i64)> = st.query_map(rusqlite::params_from_iter(params.iter()), |r| Ok((r.get(0)?, r.get(1)?))).map_err(e)?.collect::<Result<_, _>>().map_err(e)?;
            let counts = if all.is_empty() { Default::default() } else { charges::counts_sql(&self.conn, &format!("t.id IN ({})", all.iter().map(|x| x.0.to_string()).collect::<Vec<_>>().join(",")))? };
            let mut keyed: Vec<(i64, i64, Id)> = all.iter().map(|(id, n)| (billing_rank(status_of(&counts, *id)), *n, *id)).collect();
            keyed.sort_by(|x, y| if sort.descending { y.0.cmp(&x.0) } else { x.0.cmp(&y.0) }.then(x.1.cmp(&y.1)));
            let page: Vec<Id> = keyed.into_iter().skip(offset.max(0) as usize).take(limit.clamp(1, 1000) as usize).map(|k| k.2).collect();
            if page.is_empty() {
                return Ok(Page { rows: vec![], total, offset });
            }
            let ids = page.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(",");
            let pos = page.iter().enumerate().map(|(i, id)| format!("WHEN {id} THEN {i}")).collect::<Vec<_>>().join(" ");
            (format!("t.id IN ({ids})"), vec![], format!("CASE t.id {pos} END"), 0)
        } else {
            (wh, params, order, offset.max(0))
        };
        let sql = format!(
            "SELECT t.*, c.name AS client_name, a.name AS assignee_name, b.name AS board_name,
               ts.name AS status_name, ts.colour AS status_colour, ts.kind AS status_kind, tp.name AS priority_name, tp.colour AS priority_colour,
               (SELECT COALESCE(SUM((COALESCE(x.ended_at, {now}) - x.started_at + 59) / 60), 0) FROM time_entries x WHERE x.ticket_id IN {group}) AS mins,
               {due} AS due,
               (SELECT group_concat(tag, ' ') FROM (SELECT tag FROM ticket_tags g WHERE g.ticket_id=t.id ORDER BY tag)) AS tag_list,
               (SELECT m.number FROM tickets m WHERE m.id=t.merged_into) AS merged_number,
               (SELECT tm.name FROM teams tm WHERE tm.id=t.team_id) AS team_name,
               (SELECT COALESCE(SUM(c.amount), 0) FROM charges c WHERE c.ticket_id IN {group} AND c.removed=0) AS charges_total
             {from} WHERE {wh} ORDER BY {order}, t.number ASC LIMIT {limit} OFFSET {offset}",
            limit = limit.clamp(1, 1000),
            offset = offset_sql,
            group = ticket_merge::GROUP_OF_T
        );
        let mut st = self.conn.prepare(&sql).map_err(e)?;
        let rows = st
            .query_map(rusqlite::params_from_iter(params.iter()), |r| {
                let t = ticket_from_row(r)?;
                Ok(TicketRow {
                    charges_total: r.get("charges_total")?,
                    merged_into: r.get::<_, Option<i64>>("merged_number")?.map(|n| self.numbering.format(n)),
                    team: r.get("team_name")?,
                    billing: BillingStatus::NonBillable,
                    id: t.id,
                    reference: self.numbering.format(t.number),
                    title: t.title.clone(),
                    client_name: r.get("client_name")?,
                    status: chip_of(r, "status_name", "status_colour", t.status_id)?,
                    status_kind: StatusKind::from_key(&r.get::<_, String>("status_kind")?).unwrap_or(StatusKind::Open),
                    priority: chip_of(r, "priority_name", "priority_colour", t.priority_id)?,
                    assignee_name: r.get("assignee_name")?,
                    updated_at: t.updated_at,
                    age_min: (now - t.created_at).max(0) / 60,
                    sla_due_at: next_due(t.response_due_at, t.resolution_due_at).map(|x| x.0),
                    sla_kind: next_due(t.response_due_at, t.resolution_due_at).map(|x| x.1),
                    overdue: next_due(t.response_due_at, t.resolution_due_at).is_some_and(|x| x.0 < now),
                    minutes_logged: r.get("mins")?,
                    board_name: r.get("board_name")?,
                    reply: t.reply,
                    due_at: t.due_at,
                    due_overdue: due_overdue(&t, now),
                    tags: r
                        .get::<_, Option<String>>("tag_list")?
                        .map(|l| l.split(' ').map(str::to_string).collect())
                        .unwrap_or_default(),
                })
            })
            .map_err(e)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(e)?;
        // Billing status per row: counted for the page's tickets only.
        let mut rows = rows;
        if !rows.is_empty() {
            let ids: Vec<String> = rows.iter().map(|r| r.id.to_string()).collect();
            let counts = charges::counts_sql(&self.conn, &format!("t.id IN ({})", ids.join(",")))?;
            for row in rows.iter_mut() {
                row.billing = status_of(&counts, row.id);
            }
        }
        Ok(Page { rows, total, offset })
    }

    pub fn counts(&self, tech_id: Option<Id>, now: Ts) -> R<QueueCounts> {
        let active = "t.status NOT IN ('resolved','closed')";
        let q = |cond: String| -> R<i64> {
            self.conn
                .query_row(&format!("SELECT COUNT(*) FROM tickets t WHERE {active} AND {cond}"), [], |r| r.get(0))
                .map_err(e)
        };
        Ok(QueueCounts {
            active: q("1=1".into())?,
            unassigned: q("t.assignee_id IS NULL".into())?,
            overdue: q(overdue_sql(now))?,
            mine: match tech_id {
                Some(id) => q(format!("t.assignee_id={id}"))?,
                None => 0,
            },
        })
    }

    pub fn ticket_detail(&self, id: Id, tech_id: Option<Id>, now: Ts) -> R<TicketDetail> {
        let t = self.ticket(id)?;
        let client = self.client(t.client_id)?;
        let contact = match t.contact_id {
            Some(c) => self.contact(c)?,
            None => None,
        };
        let mut st = self
            .conn
            .prepare("SELECT id, ticket_id, author_id, body, internal, at, kind FROM notes WHERE ticket_id=?1 ORDER BY at, id")
            .map_err(e)?;
        let notes = st
            .query_map([id], |r| {
                Ok(Note { id: r.get(0)?, ticket_id: r.get(1)?, author_id: r.get(2)?, body: r.get(3)?, internal: r.get(4)?, at: r.get(5)?, kind: r.get::<_, Option<String>>(6)?.and_then(|k| UpdateKind::from_key(&k)) })
            })
            .map_err(e)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(e)?;
        let mut st = self
            .conn
            .prepare("SELECT id, ticket_id, by_id, from_status, to_status, at, from_status_id, to_status_id FROM status_changes WHERE ticket_id=?1 ORDER BY at, id")
            .map_err(e)?;
        let rows = self.status_defs()?;
        let chip = |key: String, row: Option<Id>| {
            let base = Status::from_key(&key).unwrap_or(Status::Open);
            let d = rows.iter().find(|d| Some(d.id) == row).or_else(|| rows.iter().find(|d| d.id == base.builtin_id())).cloned().unwrap_or_else(|| builtin_status_defs().remove(1));
            Chip { id: d.id, name: d.name, colour: d.colour }
        };
        let changes = st
            .query_map([id], |r| {
                Ok(StatusChange {
                    id: r.get(0)?,
                    ticket_id: r.get(1)?,
                    by_id: r.get(2)?,
                    from: chip(r.get(3)?, r.get(6)?),
                    to: chip(r.get(4)?, r.get(7)?),
                    at: r.get(5)?,
                })
            })
            .map_err(e)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(e)?;
        let mut st = self
            .conn
            .prepare(&format!("SELECT {TIME_COLS} FROM time_entries WHERE ticket_id=?1 ORDER BY started_at, id"))
            .map_err(e)?;
        let time = st.query_map([id], time_from_row).map_err(e)?.collect::<Result<Vec<_>, _>>().map_err(e)?;
        let running_timer = tech_id.and_then(|tid| time.iter().find(|x| x.tech_id == tid && x.running()).cloned());
        let names = |i: Option<Id>| self.tech_name(i);
        let replies = self.reply_changes(id)?;
        let types = self.work_types()?;
        let assignments = self.assignment_log(id)?;
        let mut timeline = build_timeline(&t, &notes, &changes, &time, &replies, &assignments, &types, &names, now);
        // Tickets merged into this one (#80): their timeline, time and charges are part of it.
        let sources = self.merged_sources(id)?;
        let mut time = time;
        let mut charges_all = self.ticket_charges(id)?;
        for sid in &sources {
            let s = self.ticket(*sid)?;
            let (n2, c2, t2, r2) = self.ticket_history_of(*sid)?;
            let reference = self.numbering.format(s.number);
            let a2 = self.assignment_log(*sid)?;
            timeline.extend(build_timeline(&s, &n2, &c2, &t2, &r2, &a2, &types, &names, now).into_iter().map(|item| TimelineItem::FromMerged { reference: reference.clone(), item: Box::new(item) }));
            time.extend(t2);
            charges_all.extend(self.ticket_charges(*sid)?);
        }
        sort_ticket_timeline(&mut timeline);
        let minutes_logged: i64 = time.iter().map(|x| x.minutes(now)).sum();
        let billable_minutes: i64 = time.iter().filter(|x| x.billable).map(|x| x.minutes(now)).sum();
        let (policy, calendar, sla) = ticket_clocks(&self.conn, &t, now).map_err(e)?;
        let running_late = |c: &SlaClock| c.state == ClockState::Running && c.late;
        let uncharged = charges::uncharged_in(&self.conn, Some(id), now)?.remove(&id).unwrap_or_default();
        let counts = self.charge_counts(id, now)?;
        Ok(TicketDetail {
            team: self.ticket_team(id)?,
            watchers: self.watchers(id)?,
            merged_into: self.merged_into(id)?,
            merged_from: sources.iter().map(|s| self.merged_ref(*s)).collect::<R<Vec<_>>>()?,
            charges: charges_all,
            billing: ticket_billing_status(&counts),
            uncharged,
            overdue: running_late(&sla.response) || running_late(&sla.resolution),
            calendar_name: calendar.name,
            policy,
            sla,
            board: self.board(t.board_id)?,
            category_label: self.category_label_of(t.category_id)?,
            tags: self.tags_of(t.id)?,
            due_overdue: due_overdue(&t, now),
            reference: self.numbering.format(t.number),
            assignee_name: self.tech_name(t.assignee_id),
            allowed_next: {
                let cur = rows.iter().find(|d| d.id == t.status_id).cloned();
                statuses_for_board(&rows, t.board_id).into_iter().filter(|d| cur.as_ref().is_some_and(|c| validate_status_move(c, d).is_ok())).collect()
            },
            status: rows.iter().find(|d| d.id == t.status_id).map(|d| Chip { id: d.id, name: d.name.clone(), colour: d.colour.clone() }).unwrap_or_else(|| Chip::of_status(t.status)),
            priority: self.priority_def(t.priority_id).map(|p| Chip { id: p.id, name: p.name, colour: p.colour }).unwrap_or_else(|_| Chip::of_priority(Priority::Normal)),
            minutes_logged,
            billable_minutes,
            time_by_type: time_by_type(&time, &types, now),
            running_timer,
            timeline,
            client,
            contact,
            ticket: t,
        })
    }

    /// Fills an empty file with invented sample data (clients, contacts, techs, tickets).
    pub fn seed_demo(&mut self, tickets: usize, now: Ts) -> R<()> {
        seed::seed(self, tickets, now)
    }

    pub fn is_empty(&self) -> R<bool> {
        let n: i64 = self.conn.query_row("SELECT COUNT(*) FROM clients", [], |r| r.get(0)).map_err(e)?;
        Ok(n == 0)
    }

    pub(crate) fn conn_mut(&mut self) -> &mut Connection {
        &mut self.conn
    }
}

// ---------------------------------------------------------------- SLA (free functions so the
// layout-6 upgrade can use them inside its transaction)

fn policy_from_rows(conn: &Connection, id: Id) -> rusqlite::Result<Option<SlaPolicy>> {
    let head = conn
        .query_row("SELECT id, name, calendar_id, retired FROM sla_policies WHERE id=?1", [id], |r| {
            Ok(SlaPolicy { id: r.get(0)?, name: r.get(1)?, calendar_id: r.get(2)?, targets: vec![], retired: r.get(3)? })
        })
        .optional()?;
    let Some(mut p) = head else { return Ok(None) };
    let by_id = workflow::ready(conn)?;
    let mut st = conn.prepare(if by_id { "SELECT priority_id, response_min, resolution_min FROM sla_targets WHERE policy_id=?1" } else { "SELECT priority, response_min, resolution_min FROM sla_targets WHERE policy_id=?1" })?;
    let mut targets: Vec<SlaTarget> = st
        .query_map([id], |r| {
            let pid: Id = if by_id { r.get(0)? } else { Priority::from_key(&r.get::<_, String>(0)?).unwrap_or(Priority::Normal).builtin_id() };
            Ok(SlaTarget { priority_id: pid, response_min: r.get(1)?, resolution_min: r.get(2)? })
        })?
        .collect::<Result<_, _>>()?;
    // The priority order, most urgent first; an active priority without targets borrows the
    // nearest more urgent one's (a priority added after the policy was written).
    let order = priority_defs_in(conn)?;
    let have = targets.clone();
    for pr in order.iter().filter(|x| !x.retired) {
        if !have.iter().any(|t| t.priority_id == pr.id) {
            if let Some(src) = target_fallback(&order, pr.id, |i| have.iter().any(|t| t.priority_id == i)).and_then(|i| have.iter().find(|t| t.priority_id == i)) {
                targets.push(SlaTarget { priority_id: pr.id, ..*src });
            }
        }
    }
    targets.sort_by_key(|t| order.iter().position(|x| x.id == t.priority_id).unwrap_or(usize::MAX));
    p.targets = targets;
    Ok(Some(p))
}

fn default_policy_id(conn: &Connection) -> rusqlite::Result<Id> {
    let v: Option<String> = conn.query_row("SELECT value FROM settings WHERE key='default_sla_policy'", [], |r| r.get(0)).optional()?;
    Ok(v.and_then(|x| x.parse().ok()).unwrap_or(1))
}

/// The policy, its calendar and both clocks of a ticket, from its histories.
pub(crate) fn ticket_clocks(conn: &Connection, t: &Ticket, now: Ts) -> rusqlite::Result<(SlaPolicy, Calendar, SlaClocks)> {
    let board_policy: Option<Id> = conn.query_row("SELECT sla_policy_id FROM boards WHERE id=?1", [t.board_id], |r| r.get(0)).optional()?.flatten();
    let pid = policy_for(None, board_policy, default_policy_id(conn)?);
    let policy = match policy_from_rows(conn, pid)? {
        Some(p) => p,
        None => SlaPolicy { id: 0, name: "Standard".into(), calendar_id: 0, targets: vec![], retired: false },
    };
    let calendar = conn
        .query_row("SELECT * FROM calendars WHERE id=?1", [policy.calendar_id], calendar_from_row)
        .optional()?
        .unwrap_or_else(|| Calendar::always(0, "Always (24/7)"));
    let mut changes: Vec<SlaStateChange> = vec![];
    // Each status change says whether the row it went to pauses the clock (#77).
    let rows = status_defs_in(conn)?;
    let by_id = workflow::ready(conn)?;
    let mut st = conn.prepare(if by_id { "SELECT at, to_status, to_status_id FROM status_changes WHERE ticket_id=?1 ORDER BY at, id" } else { "SELECT at, to_status, NULL FROM status_changes WHERE ticket_id=?1 ORDER BY at, id" })?;
    for row in st.query_map([t.id], |r| Ok((r.get::<_, Ts>(0)?, r.get::<_, String>(1)?, r.get::<_, Option<Id>>(2)?)))? {
        let (at, to, to_id) = row?;
        let base = Status::from_key(&to);
        let def = to_id.or(base.map(|s| s.builtin_id())).and_then(|i| rows.iter().find(|d| d.id == i));
        changes.push(SlaStateChange { at, status: base, reply: None, pauses: if by_id { def.map(|d| d.pauses_sla) } else { None } });
    }
    let mut st = conn.prepare("SELECT at, to_reply FROM reply_changes WHERE ticket_id=?1 ORDER BY at, id")?;
    for row in st.query_map([t.id], |r| Ok((r.get::<_, Ts>(0)?, r.get::<_, String>(1)?)))? {
        let (at, to) = row?;
        changes.push(SlaStateChange { at, status: None, reply: ReplyStatus::from_key(&to), pauses: None });
    }
    changes.sort_by_key(|c| c.at);
    // Never count "now" as earlier than the history itself (sample data, clock skew).
    let now = changes.iter().map(|c| c.at).chain([now, t.created_at, t.first_response_at.unwrap_or(0)]).max().unwrap_or(now);
    // Which statuses pause the clock is a setting (#30); before layout 34 the default.
    let pause = if conn.query_row("SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE name='board_managers')", [], |r| r.get::<_, bool>(0))? { escalations::sla_pause_in(conn)? } else { SlaPause::default() };
    let clocks = sla_clocks_with(&pause, &calendar, policy.target(t.priority_id), t.created_at, &changes, t.first_response_at, now);
    Ok((policy, calendar, clocks))
}

/// Works out and stores the running deadlines of one ticket, or of every ticket. Called in
/// the same transaction as each change that can move them (status, reply, priority, board,
/// policy, calendar). The deadlines do not depend on the time it is called.
pub(crate) fn recompute_sla(conn: &Connection, only: Option<Id>) -> rusqlite::Result<()> {
    let ids: Vec<Id> = match only {
        Some(id) => vec![id],
        None => {
            conn.execute("UPDATE tickets SET response_due_at=NULL, resolution_due_at=NULL WHERE status IN ('resolved','closed')", [])?;
            let mut st = conn.prepare("SELECT id FROM tickets WHERE status NOT IN ('resolved','closed')")?;
            let v = st.query_map([], |r| r.get(0))?.collect::<Result<Vec<Id>, _>>()?;
            v
        }
    };
    for id in ids {
        let Some(t) = conn.query_row("SELECT * FROM tickets WHERE id=?1", [id], ticket_from_row).optional()? else { continue };
        let (resp, resol) = if t.status.is_active() {
            let (_, _, c) = ticket_clocks(conn, &t, t.updated_at.max(t.created_at))?;
            let due = |k: &SlaClock| if k.state == ClockState::Running { k.due_at } else { None };
            (due(&c.response), due(&c.resolution))
        } else {
            (None, None)
        };
        conn.execute("UPDATE tickets SET response_due_at=?2, resolution_due_at=?3 WHERE id=?1", params![id, resp, resol])?;
    }
    Ok(())
}

/// Writes a note inside a transaction: the first response, the reply status and the SLA follow.
/// Returns the note's id.
pub(crate) fn note_in(tx: &rusqlite::Transaction, t: &Ticket, by: Option<Id>, body: &str, from: NoteFrom, kind: Option<UpdateKind>, now: Ts) -> R<Id> {
    let internal = from == NoteFrom::TechInternal;
    let author = if from == NoteFrom::Client { None } else { by };
    tx.execute(
        "INSERT INTO notes(ticket_id, author_id, body, internal, at, kind) VALUES (?1,?2,?3,?4,?5,?6)",
        params![t.id, author, body.trim(), internal, now, kind.map(|k| k.key())],
    )
    .map_err(e)?;
    let id = tx.last_insert_rowid();
    // A public reply from a tech is the first response.
    let first = if from == NoteFrom::TechPublic && by.is_some() && t.first_response_at.is_none() { Some(now) } else { t.first_response_at };
    tx.execute("UPDATE tickets SET updated_at=?2, first_response_at=?3 WHERE id=?1", params![t.id, now, first]).map_err(e)?;
    if let Some(to) = reply_after_note(from) {
        change_reply(tx, t, to, author, now)?;
    }
    recompute_sla(tx, Some(t.id)).map_err(e)?;
    Ok(id)
}

/// Records a reply-status change (history) and sets it on the ticket. Same status: nothing.
fn change_reply(tx: &rusqlite::Transaction, t: &Ticket, to: ReplyStatus, by: Option<Id>, now: Ts) -> R<()> {
    if t.reply == to {
        return Ok(());
    }
    tx.execute(
        "INSERT INTO reply_changes(ticket_id, by_id, from_reply, to_reply, at) VALUES (?1,?2,?3,?4,?5)",
        params![t.id, by, t.reply.key(), to.key(), now],
    )
    .map_err(e)?;
    tx.execute("UPDATE tickets SET reply=?2 WHERE id=?1", params![t.id, to.key()]).map_err(e)?;
    Ok(())
}

/// Columns in TIME_COLS order.
fn time_from_row(r: &Row) -> rusqlite::Result<TimeEntry> {
    Ok(TimeEntry {
        id: r.get(0)?,
        ticket_id: r.get(1)?,
        tech_id: r.get(2)?,
        started_at: r.get(3)?,
        ended_at: r.get(4)?,
        billable: r.get(5)?,
        note: r.get(6)?,
        work_type_id: r.get(7)?,
        note_id: r.get(8)?,
    })
}

const TIME_COLS: &str = "id, ticket_id, tech_id, started_at, ended_at, billable, note, work_type_id, note_id";

#[cfg(test)]
mod tests_assign_history;
#[cfg(test)]
mod tests_time_rules;
#[cfg(test)]
mod tests_cost_rates;
#[cfg(test)]
mod tests_saved_views;
#[cfg(test)]
mod tests_prefs;
#[cfg(test)]
mod tests_search;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_billing;
#[cfg(test)]
mod tests_users;
#[cfg(test)]
mod tests_dashboard;
#[cfg(test)]
mod tests_charges;
#[cfg(test)]
mod tests_updates;
#[cfg(test)]
mod tests_pending;
#[cfg(test)]
mod tests_mail;
#[cfg(test)]
mod tests_recurring;
#[cfg(test)]
mod tests_credits;
#[cfg(test)]
mod tests_reminders;
#[cfg(test)]
mod tests_glance;
#[cfg(test)]
mod tests_ticket_schedule;
#[cfg(test)]
mod tests_checklists;
#[cfg(test)]
mod tests_links;
#[cfg(test)]
mod tests_timers;
#[cfg(test)]
mod tests_usage;
#[cfg(test)]
mod tests_nodes;
#[cfg(test)]
mod tests_products;
#[cfg(test)]
mod tests_renewals;
#[cfg(test)]
mod tests_escalations;
#[cfg(test)]
mod tests_timesheets;
#[cfg(test)]
mod tests_reports;
#[cfg(test)]
mod tests_assets;
#[cfg(test)]
mod tests_asset_io;
#[cfg(test)]
mod tests_interactions;
#[cfg(test)]
mod tests_accounting;
#[cfg(test)]
mod tests_prepaid;
#[cfg(test)]
mod tests_level;
#[cfg(test)]
mod tests_action1;
#[cfg(test)]
mod tests_intake;
#[cfg(test)]
mod tests_integrations;
#[cfg(test)]
mod tests_quotes;
#[cfg(test)]
mod tests_schedule;
#[cfg(test)]
mod tests_projects;
#[cfg(test)]
mod tests_surveys;
#[cfg(test)]
mod tests_card_payments;
#[cfg(test)]
mod tests_refund_credit;
#[cfg(test)]
mod tests_quote_billing;
#[cfg(test)]
mod tests_automation;
#[cfg(test)]
mod tests_templates;
#[cfg(test)]
mod tests_template_use;
#[cfg(test)]
mod tests_outside_clients;
#[cfg(test)]
mod tests_workflow;
#[cfg(test)]
mod tests_credit_expiry;
#[cfg(test)]
mod tests_merge;
#[cfg(test)]
mod tests_teams;
