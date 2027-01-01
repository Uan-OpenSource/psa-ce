//! One ticket: the header, the timeline on the left, and on the right the timer, Log time and the
//! details. The server's `ticket_detail` answer is the whole page; every change asks for it again.

mod around;
mod charges;
mod checklists;
mod composer;
mod edit;
mod links;
mod merge;
mod side;
mod timeline;

use crate::backend::Ask;
use crate::theme::*;
use crate::{Screen, State};
use rune::{El, TextEdit, Tx, col, row};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::data::Chip;

#[derive(Deserialize, Clone)]
pub struct Named {
    pub id: i64,
    pub name: String,
}

#[derive(Deserialize, Clone)]
pub struct Record {
    pub id: i64,
    pub title: String,
    pub priority_id: i64,
    pub assignee_id: Option<i64>,
    pub board_id: i64,
    pub category_id: Option<i64>,
}

#[derive(Deserialize, Clone)]
pub struct Person {
    /// Set for the client.
    #[serde(default)]
    pub id: i64,
    pub name: String,
    pub phone: String,
    #[serde(default)]
    pub email: String,
}

#[derive(Deserialize, Clone)]
pub struct Event {
    pub kind: String,
    pub when: String,
    pub who: String,
    pub title: String,
    pub body: String,
    pub internal: bool,
    pub running: bool,
    pub from: String,
}

#[derive(Deserialize, Clone)]
pub struct Running {
    pub started_at: i64,
    #[serde(default)]
    pub note: String,
}

#[derive(Deserialize, Clone)]
pub struct Merged {
    pub id: i64,
    pub reference: String,
    pub title: String,
}

#[derive(Deserialize, Clone)]
pub struct TypeRow {
    pub name: String,
    pub logged: String,
    pub billable: String,
}

/// A file that came with the ticket's email.
#[derive(Deserialize, Clone)]
pub struct Attachment {
    pub id: i64,
    pub filename: String,
    pub size: String,
    pub from: String,
}

/// The parts of `ticket_detail` this page reads.
#[derive(Deserialize, Clone)]
pub struct Detail {
    pub ticket: Record,
    pub reference: String,
    pub client: Person,
    pub contact: Option<Person>,
    pub board: Named,
    pub category_label: Option<String>,
    pub tags: Vec<String>,
    pub status: Chip,
    pub priority: Chip,
    pub reply_label: String,
    pub created: String,
    pub policy_text: String,
    pub respond: String,
    pub resolve: String,
    pub logged: String,
    pub billable: String,
    pub by_type: Vec<TypeRow>,
    pub due: String,
    pub due_overdue: bool,
    pub overdue: bool,
    pub events: Vec<Event>,
    pub now: i64,
    pub running_timer: Option<Running>,
    pub merged_into: Option<Merged>,
    pub merged_from: Vec<Merged>,
    pub assignee_name: Option<String>,
    /// The statuses the ticket can move to now.
    pub allowed: Vec<Status>,
    pub can_resolve_close: bool,
    /// The due date as a date box takes it, or "".
    pub due_input: String,
    pub team: Option<Named>,
    pub watchers: Vec<Watcher>,
    /// The signed-in person watches it.
    pub watching: bool,
    pub charge_rows: Vec<charges::Line>,
    /// What of the billable time nothing will bill, in a sentence, or "".
    pub uncharged_text: String,
    /// The client's prepaid hours, when it has any.
    pub prepaid: Option<charges::Prepaid>,
    /// The satisfaction survey in a sentence, or "".
    pub survey: String,
    pub survey_follow_up: Option<i64>,
}

#[derive(Deserialize, Clone)]
pub struct Watcher {
    pub tech_id: i64,
    pub name: String,
}

#[derive(Deserialize, Clone)]
pub struct Status {
    pub key: i64,
    pub label: String,
}

#[derive(Deserialize, Clone)]
pub struct Priority {
    pub id: i64,
    pub name: String,
    pub retired: bool,
}

/// What `boot` says about the people and priorities to choose from.
#[derive(Deserialize)]
pub struct Boot {
    pub techs: Vec<Named>,
    pub priorities: Vec<Priority>,
}

#[derive(Deserialize, Clone)]
pub struct Kind {
    pub key: String,
    pub label: String,
}

#[derive(Deserialize, Clone)]
pub struct Canned {
    pub name: String,
    pub body: String,
    pub retired: bool,
}

#[derive(Deserialize)]
pub struct Choices {
    pub kinds: Vec<Kind>,
    pub canned: Vec<Canned>,
}

#[derive(Deserialize, Clone)]
pub struct WorkType {
    pub id: i64,
    pub name: String,
    pub billable: bool,
    pub retired: bool,
}

/// The pick lists, asked for when a ticket is opened.
#[derive(Default)]
pub struct Lists {
    pub techs: Vec<Named>,
    pub priorities: Vec<Priority>,
    pub kinds: Vec<Kind>,
    pub canned: Vec<Canned>,
    pub work_types: Vec<WorkType>,
}

#[derive(Default)]
pub struct TicketPage {
    pub id: i64,
    /// Where "back" goes.
    pub back: Screen,
    pub detail: Option<Detail>,
    pub attachments: Vec<Attachment>,
    /// The clock the running timer is counted against.
    pub now: i64,
    pub minutes: TextEdit,
    pub time_note: TextEdit,
    /// Unset takes the work type's own default.
    pub billable: Option<bool>,
    pub note: TextEdit,
    /// "internal", "public" (our reply) or "client" (what the client said).
    pub visibility: &'static str,
    /// The kind of update; empty is a plain update.
    pub kind: String,
    pub update_minutes: TextEdit,
    pub use_timer: bool,
    pub email_contact: bool,
    pub edit: edit::Edit,
    pub checklists: checklists::Checklists,
    pub links: links::Links,
    pub merge: merge::Merge,
    pub charges: charges::Charges,
    pub around: around::Around,
}

/// Opens a ticket, to come back to the screen that is showing now.
pub fn open(s: &mut State, id: i64) {
    let back = if s.screen == Screen::Ticket { s.ticket.back } else { s.screen };
    s.ticket = TicketPage { id, back, ..Default::default() };
    crate::shell::open(s, Screen::Ticket);
}

pub fn load(s: &mut State) {
    s.ask("work_types", json!({}), |s, types| s.lists.work_types = types);
    s.ask("boot", json!({}), |s, boot: Boot| (s.lists.techs, s.lists.priorities) = (boot.techs, boot.priorities));
    s.ask("canned_responses", json!({}), |s, c: Choices| (s.lists.kinds, s.lists.canned) = (c.kinds, c.canned));
    edit::load(s);
    checklists::load(s);
    charges::load(s);
    reload(s);
}

pub(crate) fn reload(s: &mut State) {
    let id = s.ticket.id;
    s.ask("ticket_detail", json!({ "id": id }), move |s, detail: Detail| {
        // Another ticket may have been opened while this answer was on its way.
        if s.ticket.id == id {
            s.ticket.now = detail.now;
            s.ticket.edit.read(&detail);
            let client = detail.client.id;
            if s.ticket.detail.is_none() {
                links::choices(s, client);
            }
            around::client(s, client);
            s.ticket.detail = Some(detail);
        }
    });
    around::reload(s);
    checklists::reload(s);
    links::reload(s);
    s.ask("ticket_attachments", json!({ "ticketId": id }), move |s, files: Vec<Attachment>| {
        if s.ticket.id == id {
            s.ticket.attachments = files;
        }
    });
}

/// Sends a change and, once it is accepted, reads the ticket again. A refusal is shown above the
/// page and leaves what was typed.
fn act<T: DeserializeOwned + 'static>(s: &mut State, cmd: &'static str, args: Value, done: impl FnOnce(&mut State, T) + Send + 'static) {
    if s.saving {
        return;
    }
    s.saving = true;
    s.error = None;
    s.note = None;
    s.ask(cmd, args, move |s, answer: T| {
        s.saving = false;
        done(s, answer);
        reload(s);
    });
}

fn unix_now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

/// Keeps a running timer counting; true when the second shown has changed.
pub fn tick(s: &mut State, tx: &mut Tx) -> bool {
    if s.screen == Screen::Ticket {
        charges::tick(s);
    }
    let running = s.ticket.detail.as_ref().is_some_and(|d| d.running_timer.is_some()) || s.ticket.around.elsewhere.is_some();
    if s.screen != Screen::Ticket || !running {
        return false;
    }
    tx.wake_after(std::time::Duration::from_millis(250));
    let now = unix_now();
    let changed = now != s.ticket.now;
    s.ticket.now = now;
    changed
}

/// The newest ticket waiting on somebody, which in the sample data has a timeline to show.
pub fn scene(s: &mut State, ask: &Ask) -> Result<(), String> {
    let page: crate::data::Page = ask.get("list_tickets", crate::queue::request(s))?;
    let mut best: Option<(usize, i64, Detail)> = None;
    for r in page.rows.iter().take(40) {
        let d: Detail = ask.get("ticket_detail", json!({ "id": r.id }))?;
        if best.as_ref().is_none_or(|b| d.events.len() > b.0) {
            best = Some((d.events.len(), r.id, d));
        }
    }
    let (_, id, detail) = best.ok_or("there are no tickets")?;
    s.lists.work_types = ask.get("work_types", json!({}))?;
    let boot: Boot = ask.get("boot", json!({}))?;
    let choices: Choices = ask.get("canned_responses", json!({}))?;
    (s.lists.techs, s.lists.priorities, s.lists.kinds, s.lists.canned) = (boot.techs, boot.priorities, choices.kinds, choices.canned);
    let attachments = ask.get("ticket_attachments", json!({ "ticketId": id }))?;
    let mut edit = edit::Edit::default();
    edit::scene(&mut edit, ask, &detail)?;
    let (mut lists, mut linked) = Default::default();
    checklists::scene(&mut lists, ask, id)?;
    links::scene(&mut linked, ask, id, detail.client.id)?;
    let mut charged = charges::Charges::default();
    charges::scene(&mut charged, ask)?;
    let mut around = around::Around::default();
    around::scene(&mut around, ask, id, detail.client.id)?;
    s.ticket = TicketPage { id, around, attachments, edit, checklists: lists, links: linked, charges: charged, back: Screen::Queue, now: detail.now, detail: Some(detail), ..Default::default() };
    Ok(())
}

/// `scene` with the merge panel open.
pub fn scene_merge(s: &mut State, ask: &Ask) -> Result<(), String> {
    scene(s, ask)?;
    let id = s.ticket.id;
    merge::scene(&mut s.ticket.merge, ask, id)
}

/// `scene` with charges and a time preview.
pub fn scene_charges(s: &mut State, ask: &Ask) -> Result<(), String> {
    scene(s, ask)?;
    charges::scene_typed(s, ask)
}

fn chip(c: &Chip, p: &Pal) -> El {
    let colour = chip_colour(&c.colour, p);
    row().h(22.0).px(8.0).items_center().radius(11.0).border(1.0, colour.alpha(0.6)).child(t(c.name.clone(), STRONG, colour))
}

pub fn view(s: &State, p: &Pal, layer: &mut Vec<El>) -> El {
    let back = s.ticket.back;
    let from = match back {
        Screen::Dashboard => "← Dashboard",
        Screen::Schedule => "← Schedule",
        Screen::Clients => "← Client",
        Screen::Assets => "← Assets",
        Screen::Projects => "← Projects",
        Screen::Timesheets => "← Timesheets",
        Screen::Unsorted => "← Unsorted mail",
        _ => "← Queue",
    };
    let back_button = button("back", from, false, p).on_press(move |s: &mut State| crate::shell::open(s, back));
    let mut head = row().w_full().h(48.0).min_h(48.0).px(12.0).gap(10.0).items_center().fill(p.panel).border_sides([0.0, 0.0, 1.0, 0.0], p.line).child(back_button);
    let Some(d) = &s.ticket.detail else {
        return col().key("loading").w_full().h_full().child(head)
            .children(s.error.as_deref().map(|e| banner(e, true, p)))
            .children(s.error.is_none().then(|| row().padding(12.0).child(t("Loading…", BODY, p.muted))));
    };
    head = head
        .child(t(d.reference.clone(), BODY, p.muted).key("reference"))
        .child(row().key("title").w(0.0).grow(1.0).shrink().child(cut(d.ticket.title.clone(), TITLE, p.ink)))
        .children(around::chip(s, p))
        .children(d.overdue.then(|| t("Overdue", STRONG, p.bad).key("overdue")))
        .child(chip(&d.priority, p).key("priority"))
        .child(chip(&d.status, p).key("status"))
        .children(merge::may(s, d).then(|| button("merge", "Merge…", s.ticket.merge.open, p).on_press(merge::toggle)));
    col().key("ticket").w_full().h_full()
        .child(head.key("head"))
        .children(around::banner(s, p))
        .children(merge::links(d, p))
        .children(merge::panel(s, p))
        .child(row().key("body").w_full().grow(1.0).min_h(0.0)
            .child(col().w(0.0).grow(1.0).shrink().h_full()
                .child(col().key("events").w_full().grow(1.0).min_h(0.0).child(timeline::view(s, d, p)))
                // Below the timeline, so a message never moves a button that was just pressed.
                .children(s.error.as_deref().map(|e| banner(e, true, p)))
                .children(s.note.as_deref().map(|n| banner(n, false, p)))
                .children(composer::view(s, d, p, layer)))
            .child(side::view(s, d, p, layer)))
}
