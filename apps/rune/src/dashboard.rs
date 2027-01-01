//! The first screen after sign-in: a strip of the figures that matter first, my work beside the
//! service, money, and everyone's running timers. Each figure opens the list behind it. Which
//! sections there are comes from the server, by the person's roles.

use crate::State;
use crate::backend::Ask;
use crate::queue::Queue;
use crate::theme::*;
use crate::widgets::{card, empty, field, grid, right};
use crate::{Screen, shell};
use rune::tok::Family;
use rune::{Color, Cursor, El, ScrollSpec, TextEdit, TextStyle, col, row};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize, Clone)]
pub struct Ticket {
    id: i64,
    reference: String,
    title: String,
    client: String,
    sla: String,
    overdue: bool,
    age: String,
}

#[derive(Deserialize, Clone)]
pub struct Timer {
    ticket_id: i64,
    reference: String,
}

#[derive(Deserialize, Clone)]
pub struct Today {
    my_open: i64,
    my_breached: i64,
    my_due_soon: i64,
    my_top: Vec<Ticket>,
    timer: Option<Timer>,
    hours_today: String,
    hours_week: String,
    new_unassigned: i64,
    logs_time: bool,
}

#[derive(Deserialize, Clone)]
pub struct Priority {
    key: i64,
    label: String,
}

#[derive(Deserialize, Clone)]
pub struct Board {
    board_id: i64,
    board_name: String,
    by_priority: Vec<i64>,
    total: i64,
}

#[derive(Deserialize, Clone)]
pub struct Ops {
    opened_today: i64,
    closed_today: i64,
    updated_today: i64,
    due_today: i64,
    due_date_soon: i64,
    stale: i64,
    stale_days: i64,
    responded_30: i64,
    avg_first_response: String,
    resolved_30: i64,
    avg_resolve: String,
    active_clients: i64,
    active_tickets: i64,
    per_client: String,
}

#[derive(Deserialize, Clone)]
pub struct Health {
    priorities: Vec<Priority>,
    boards: Vec<Board>,
    at_risk: i64,
    breached: i64,
    resolved_30: i64,
    met_30: i64,
    missed_30: i64,
    met_text: String,
    waiting_on_us: i64,
    uncharged: i64,
    waiting_top: Vec<Ticket>,
    ops: Ops,
}

#[derive(Deserialize, Clone)]
pub struct Owed {
    current: String,
    days_1_30: String,
    days_31_60: String,
    over_60: String,
    total: String,
}

#[derive(Deserialize, Clone)]
pub struct Money {
    unbilled_hours: String,
    unbilled_amount: String,
    drafts: i64,
    drafts_total: String,
    owed: Owed,
    owed_parts: Vec<i64>,
    overdue: String,
    overdue_invoices: i64,
    paid_month: String,
    paid_month_count: i64,
    mrr: String,
    mrr_contracts: i64,
    renewals: i64,
}

#[derive(Deserialize, Clone)]
pub struct View {
    today: Option<Today>,
    health: Option<Health>,
    money: Option<Money>,
    timesheets: Option<i64>,
}

#[derive(Deserialize, Clone)]
pub struct ListRow {
    cells: Vec<String>,
    ticket_id: Option<i64>,
    client_id: Option<i64>,
}

#[derive(Deserialize, Clone)]
pub struct List {
    title: String,
    columns: Vec<String>,
    numeric: Vec<bool>,
    rows: Vec<ListRow>,
    total: String,
}

#[derive(Deserialize, Clone)]
pub struct Booking {
    id: i64,
    ticket_id: Option<i64>,
    title: String,
}

#[derive(Deserialize, Clone)]
pub struct Booked {
    entry: Booking,
    kind_label: String,
    ticket_ref: String,
    ticket_title: String,
    client: String,
    when: String,
    conflicts: Vec<String>,
}

#[derive(Deserialize, Clone)]
pub struct Running {
    entry_id: i64,
    tech_id: i64,
    tech: String,
    ticket_id: i64,
    reference: String,
    title: String,
    client: String,
    work_type: String,
    long: bool,
}

#[derive(Deserialize, Clone)]
pub struct RunningView {
    timer: Running,
    running: String,
}

#[derive(Deserialize, Clone)]
pub struct Timers {
    timers: Vec<RunningView>,
    long_hours: i64,
    long_count: i64,
    stops: Vec<String>,
}

#[derive(Deserialize, Clone)]
pub struct Failing {
    id: String,
    name: String,
    sentence: String,
}

#[derive(Default)]
pub struct Dashboard {
    view: Option<View>,
    booked: Option<Vec<Booked>>,
    timers: Option<Timers>,
    failing: Vec<Failing>,
    /// The list a figure opened.
    pub list: Option<List>,
    /// It has just arrived and is to be scrolled to.
    pub reveal: bool,
    /// Whose timer is being stopped, and why.
    pub stopping: Option<i64>,
    why: TextEdit,
    said: Option<String>,
    /// "Timers stopped by someone else" is open.
    stops: bool,
}

fn can(s: &State, key: &str) -> bool {
    s.me.as_ref().is_some_and(|m| m.can(key))
}

fn figures(s: &mut State) {
    s.ask("dashboard", json!({}), |s, v: View| s.dashboard.view = Some(v));
}

fn timers(s: &mut State) {
    if can(s, "action.manage_timers") {
        s.ask("active_timers", json!({}), |s, v: Timers| s.dashboard.timers = Some(v));
    }
}

pub fn load(s: &mut State) {
    let view = s.dashboard.view.take();
    // The figures as they were stand until the new ones arrive, so nothing jumps.
    s.dashboard = Dashboard { view, ..Default::default() };
    figures(s);
    timers(s);
    if can(s, "schedule.view") {
        s.ask("my_schedule", json!({}), |s, list: Vec<Booked>| s.dashboard.booked = Some(list));
    }
    s.ask("dashboard_integrations", json!({}), |s, list: Vec<Failing>| s.dashboard.failing = list);
}

fn drill(s: &mut State, cmd: &'static str, args: Value) {
    s.dashboard.list = None;
    s.error = None;
    s.ask(cmd, args, |s, list: List| {
        s.dashboard.list = Some(list);
        s.dashboard.reveal = true;
    });
}

fn stop(s: &mut State) {
    let Some(tech) = s.dashboard.stopping else { return };
    s.dashboard.said = None;
    s.change("stop_tech_timer", json!({ "techId": tech, "note": s.dashboard.why.text.clone() }), |s, said: String| {
        s.dashboard.said = Some(said);
        s.dashboard.stopping = None;
        figures(s);
        timers(s);
    });
}

pub fn scene(s: &mut State, ask: &Ask) -> Result<(), String> {
    s.dashboard.view = Some(ask.get("dashboard", json!({}))?);
    if can(s, "schedule.view") {
        s.dashboard.booked = Some(ask.get("my_schedule", json!({}))?);
    }
    if can(s, "action.manage_timers") {
        s.dashboard.timers = Some(ask.get("active_timers", json!({}))?);
    }
    s.dashboard.failing = ask.get("dashboard_integrations", json!({}))?;
    Ok(())
}

/// With a list open, and nothing above the money so that it shows.
pub fn scene_list(s: &mut State, ask: &Ask) -> Result<(), String> {
    scene(s, ask)?;
    s.dashboard.list = Some(ask.get("dashboard_overdue", json!({}))?);
    if let Some(v) = &mut s.dashboard.view {
        (v.today, v.health) = (None, None);
    }
    Ok(())
}

// ------------------------------------------------------------------ figures

/// What opening a figure does.
#[derive(Clone, Copy)]
enum Open {
    /// The queue: whose, which list, and the column it is sorted by with whether it descends.
    Queue(&'static str, Option<&'static str>, &'static str, bool),
    List(&'static str, Option<&'static str>),
    Drafts,
    Owed,
}

fn follow(s: &mut State, open: Open) {
    match open {
        Open::Queue(whose, set, column, descending) => crate::queue::show(s, Queue { whose, set, sort: Some((column, descending)), ..Default::default() }),
        Open::List(cmd, period) => drill(s, cmd, period.map_or_else(|| json!({}), |p| json!({ "period": p }))),
        Open::Drafts => crate::invoices::open_on(s, None, "draft", None),
        Open::Owed => shell::open(s, Screen::Owed),
    }
}

#[derive(Clone)]
struct Fig {
    id: &'static str,
    label: &'static str,
    value: String,
    bad: bool,
    /// What the tile's link line says it opens.
    link: &'static str,
    /// The whole sentence: shown on pointing at the figure, and read to a screen reader.
    detail: String,
    open: Open,
}

fn fig(id: &'static str, label: &'static str, value: impl ToString, open: Open) -> Fig {
    Fig { id, label, value: value.to_string(), bad: false, link: "", detail: label.to_string(), open }
}

impl Fig {
    fn link(mut self, link: &'static str) -> Fig {
        self.link = link;
        self
    }
    fn detail(mut self, detail: impl Into<String>) -> Fig {
        self.detail = detail.into();
        self
    }
    fn bad(mut self, bad: bool) -> Fig {
        self.bad = bad;
        self
    }
}

/// Every figure once.
fn all(v: &View) -> Vec<Fig> {
    use Open::{List, Queue as Q};
    let mut out = Vec::new();
    let tickets = "Open tickets";
    if let Some(x) = &v.today {
        out.push(fig("my_open", "Mine open", x.my_open, Q("me", None, "sla", false)).link(tickets).detail("My open tickets"));
        out.push(fig("my_breached", "Mine overdue", x.my_breached, Q("me", Some("breached"), "sla", false)).link(tickets).bad(x.my_breached > 0).detail("My tickets past an SLA deadline"));
        out.push(fig("my_due_soon", "Mine due in 4 hours", x.my_due_soon, Q("me", Some("due_soon"), "sla", false)).link(tickets).detail("My tickets with an SLA deadline in the next 4 hours"));
        out.push(fig("new_unassigned", "Unassigned", x.new_unassigned, Q("anyone", Some("new_unassigned"), "queue", false)).link(tickets).detail("New tickets nobody is assigned to"));
        if x.logs_time {
            out.push(fig("hours_today", "My hours today", &x.hours_today, List("dashboard_time", Some("today"))).link("Open time"));
            out.push(fig("hours_week", "My hours this week", &x.hours_week, List("dashboard_time", Some("week"))).link("Open time"));
        }
    }
    if let Some(n) = v.timesheets {
        out.push(fig("timesheets", "Timesheets waiting", n, List("dashboard_timesheets", None)).link("Open timesheets").detail("Timesheets to approve"));
    }
    if let Some(h) = &v.health {
        let o = &h.ops;
        out.push(fig("at_risk", "SLA at risk", h.at_risk, Q("anyone", Some("at_risk"), "sla", false)).link(tickets).detail("SLA at risk (70% of the time used)"));
        out.push(fig("breached", "SLA breached", h.breached, Q("anyone", Some("breached"), "sla", false)).bad(h.breached > 0).detail("Open tickets past an SLA deadline"));
        out.push(fig("met_30", "SLA met, 30 days", &h.met_text, Q("anyone", Some("resolved30"), "updated", true)).detail(format!("SLA met, last 30 days ({} of {})", h.met_30, h.resolved_30)));
        out.push(fig("missed_30", "SLA missed, 30 days", h.missed_30, Q("anyone", Some("missed30"), "updated", true)).detail("Missed SLA, last 30 days"));
        out.push(fig("waiting_on_us", "Waiting on us", h.waiting_on_us, Q("anyone", Some("waiting_on_us"), "waiting", false)));
        out.push(fig("uncharged", "Time not charged", h.uncharged, Q("anyone", Some("uncharged"), "updated", true)).bad(h.uncharged > 0).detail("Tickets with billable time nothing will bill (last 90 days)"));
        out.push(fig("opened_today", "Opened today", o.opened_today, Q("anyone", Some("opened_today"), "age", false)));
        out.push(fig("closed_today", "Resolved or closed today", o.closed_today, Q("anyone", Some("closed_today"), "updated", true)));
        out.push(fig("updated_today", "Updated today", o.updated_today, Q("anyone", Some("updated_today"), "updated", true)));
        out.push(fig("due_today", "Due today", o.due_today, Q("anyone", Some("due_today"), "due", false)).bad(o.due_today > 0).detail("Due date today"));
        out.push(fig("due_date_soon", "Due in 3 days", o.due_date_soon, Q("anyone", Some("due_date_soon"), "due", false)).detail("Due date in the next 3 days"));
        let days = if o.stale_days == 1 { "day" } else { "days" };
        out.push(fig("stale", "Stale", o.stale, Q("anyone", Some("stale"), "updated", false)).bad(o.stale > 0).detail(format!("Stale (no update in {} {days})", o.stale_days)));
        out.push(fig("avg_first_response", "Avg first response", &o.avg_first_response, Q("anyone", Some("responded30"), "age", false)).detail(format!("Average first response, 30 days ({} tickets)", o.responded_30)));
        out.push(fig("avg_resolve", "Avg time to resolve", &o.avg_resolve, Q("anyone", Some("resolved30"), "updated", true)).detail(format!("Average time to resolve, 30 days ({} tickets)", o.resolved_30)));
        out.push(fig("per_client", "Tickets per client", &o.per_client, List("dashboard_client_load", None)).detail(format!("Tickets per active client ({} on {})", o.active_tickets, o.active_clients)));
    }
    if let Some(m) = &v.money {
        let total = if m.owed.total.is_empty() { "$0.00" } else { &m.owed.total };
        out.push(fig("unbilled", "Unbilled time", &m.unbilled_amount, List("dashboard_unbilled", None)).link("Open unbilled time").detail(format!("Unbilled time ({})", m.unbilled_hours)));
        out.push(fig("overdue", "Overdue invoices", &m.overdue, List("dashboard_overdue", None)).link("Open invoices").bad(m.overdue_invoices > 0).detail(format!("Overdue invoices ({})", m.overdue_invoices)));
        out.push(fig("owed", "Money owed", total, Open::Owed).link("Open Money owed"));
        out.push(fig("drafts", "Drafts to finalize", &m.drafts_total, Open::Drafts).link("Open drafts").detail(format!("Draft invoices to finalize ({})", m.drafts)));
        out.push(fig("paid_month", "Paid this month", &m.paid_month, List("dashboard_paid", None)).link("Open payments").detail(format!("Paid this month ({})", m.paid_month_count)));
        out.push(fig("mrr", "Monthly recurring", &m.mrr, List("dashboard_mrr", None)).link("Open contracts").detail(format!("Monthly recurring ({} contracts)", m.mrr_contracts)));
        out.push(fig("renewals", "Renewals in 90 days", m.renewals, List("dashboard_renewals", None)).link("Open renewals").detail("Contract renewals in the next 90 days"));
    }
    out
}

fn small() -> TextStyle {
    TextStyle::new(11.0, 400.0).family(Family::Named("Inter"))
}

fn pressable(f: &Fig, p: &Pal) -> El {
    let open = f.open;
    col().key(format!("figure-{}", f.id)).w(0.0).grow(1.0).shrink().justify_center().px(8.0).radius(6.0).border(1.0, p.line).hover_fill(p.sunk)
        .cursor(Cursor::Pointer).focusable(true).role("button").label(format!("{}: {}", f.detail, f.value)).help(f.detail.clone())
        .on_press(move |s: &mut State| follow(s, open))
}

/// Tiles of one size in equal columns that fill the row; each says what opening it shows.
fn tiles(figs: &[Fig], p: &Pal) -> El {
    row().key("tiles").w_full().gap(8.0).children(figs.iter().map(|f| {
        pressable(f, p).h(78.0)
            .child(cut(f.value.clone(), TITLE, if f.bad { p.bad } else { p.ink }))
            .child(cut(f.label, small(), p.muted))
            .child(cut(f.link, small(), p.accent))
    }))
}

/// A service figure, lower than a tile.
fn stat(f: &Fig, p: &Pal) -> El {
    pressable(f, p).h(46.0).child(cut(f.value.clone(), STRONG, if f.bad { p.bad } else { p.accent })).child(cut(f.label, small(), p.muted))
}

fn heading(text: &str, p: &Pal) -> El {
    t(text, SMALL, p.muted).key(format!("heading-{text}"))
}

fn ticket_list(label: &str, rows: &[Ticket], none: &str, p: &Pal) -> El {
    let lines = rows.iter().map(|x| {
        let id = x.id;
        let due = if x.sla.is_empty() { &x.age } else { &x.sla };
        row().key(format!("dash-{}", x.id)).w_full().h(24.0).min_h(24.0).px(4.0).gap(8.0).items_center().hover_fill(p.sunk).cursor(Cursor::Pointer).focusable(true)
            .role("button").label(format!("Open {} {} ({})", x.reference, x.title, x.client))
            .child(col().w(70.0).min_w(70.0).child(t(x.reference.clone(), BODY, p.ink)))
            .child(col().w(0.0).grow(1.0).shrink().child(cut(x.title.clone(), BODY, p.ink)))
            .child(col().w(150.0).min_w(150.0).child(right(cut(due.clone(), if x.overdue { STRONG } else { BODY }, if x.overdue { p.bad } else { p.muted }))))
            .on_press(move |s: &mut State| crate::ticket::open(s, id))
    });
    col().key(format!("list-{label}")).w_full().gap(2.0)
        .child(heading(label, p))
        .children(rows.is_empty().then(|| empty(none, p)))
        .children(lines)
}

/// What the schedule holds for me from now to the end of tomorrow.
fn booked(rows: &[Booked], p: &Pal) -> El {
    let lines = rows.iter().map(|x| {
        let what = match x.entry.ticket_id {
            Some(id) => {
                let title = if x.entry.title.is_empty() { &x.ticket_title } else { &x.entry.title };
                let client = if x.client.is_empty() { String::new() } else { format!(" ({})", x.client) };
                row().key("what").h(22.0).items_center().cursor(Cursor::Pointer).focusable(true).role("button").label(format!("Open booked {}", x.ticket_ref))
                    .child(cut(format!("{} {title}{client}", x.ticket_ref), BODY, p.accent))
                    .on_press(move |s: &mut State| crate::ticket::open(s, id))
            }
            None => row().key("what").h(22.0).items_center().child(cut(format!("{}: {}", x.kind_label, x.entry.title), BODY, p.ink)),
        };
        col().key(format!("booked-{}", x.entry.id)).w_full()
            .child(row().w_full().gap(8.0).items_center().child(t(x.when.clone(), BODY, p.ink)).child(col().w(0.0).grow(1.0).shrink().child(what)))
            .children(x.conflicts.first().map(|c| t(format!("⚠ {c}"), BODY, p.bad).key("clash").wrap()))
    });
    col().key("booked").w_full().gap(2.0)
        .child(heading("BOOKED FOR ME, TODAY AND TOMORROW", p))
        .children(rows.is_empty().then(|| empty("Nothing booked.", p)))
        .children(lines)
}

fn my_work(s: &State, x: &Today, health: Option<&Health>, figs: &[Fig], p: &Pal) -> El {
    let timer = x.logs_time.then(|| match &x.timer {
        Some(timer) => {
            let id = timer.ticket_id;
            row().key("my-timer").h(22.0).items_center().cursor(Cursor::Pointer).focusable(true).role("button").label(format!("Timer running on {}", timer.reference))
                .child(t(format!("Timer running on {}", timer.reference), BODY, p.accent))
                .on_press(move |s: &mut State| crate::ticket::open(s, id))
        }
        None => row().key("my-timer").h(22.0).items_center().child(t("No timer running.", BODY, p.muted)),
    });
    card("My work", p).w(0.0).grow(1.0).shrink()
        .children((!figs.is_empty()).then(|| tiles(figs, p)))
        .children(timer)
        .children(s.dashboard.booked.as_ref().map(|b| booked(b, p)))
        .child(ticket_list("MY TICKETS, OVERDUE AND DUE SOONEST FIRST", &x.my_top, "Nothing assigned to you.", p))
        .children(health.map(|h| ticket_list("WAITING ON US LONGEST", &h.waiting_top, "Nothing waits on us.", p)))
}

/// Open tickets by board and priority; each count opens the queue on them.
fn board_load(h: &Health, p: &Pal) -> El {
    const NUM: f32 = 70.0;
    let line = || row().w_full().h(24.0).min_h(24.0).gap(8.0).items_center().border_sides([0.0, 0.0, 1.0, 0.0], p.line);
    let slot = |e: El| row().w(NUM).min_w(NUM).justify_end().child(e);
    let count = |key: String, n: i64, board: (i64, String), priority: Option<(i64, String)>| {
        if n == 0 {
            return slot(t("0", BODY, p.muted)).key(key);
        }
        let of = priority.as_ref().map_or("all", |x| x.1.as_str());
        slot(row().key(key).px(4.0).h(20.0).center().radius(4.0).hover_fill(p.sel).cursor(Cursor::Pointer).focusable(true).role("button")
            .label(format!("{}, {of}: {n}", board.1))
            .child(t(n.to_string(), STRONG, p.accent))
            .on_press(move |s: &mut State| crate::queue::show(s, Queue { board: Some(board.clone()), priority: priority.clone(), whose: "anyone", ..Default::default() })))
    };
    let head = h.priorities.iter().fold(line().key("head").child(col().w(0.0).grow(1.0).shrink().child(t("Board", SMALL, p.muted))), |out, x| out.child(slot(t(x.label.clone(), SMALL, p.muted))))
        .child(slot(t("All", SMALL, p.muted)));
    let rows = h.boards.iter().map(|b| {
        let board = (b.board_id, b.board_name.clone());
        let cells = h.priorities.iter().zip(&b.by_priority).map(|(x, n)| count(format!("cell-{}-{}", b.board_id, x.key), *n, board.clone(), Some((x.key, x.label.clone()))));
        line().key(format!("board-{}", b.board_id)).child(col().w(0.0).grow(1.0).shrink().child(cut(b.board_name.clone(), BODY, p.ink)))
            .children(cells)
            .child(count(format!("cell-{}-all", b.board_id), b.total, board.clone(), None))
    });
    col().key("board-load").w_full().child(head).children(rows)
}

/// The money owed by age, as one bar and its four amounts.
fn owed_bar(m: &Money, p: &Pal) -> El {
    let parts = [
        ("Current", &m.owed.current, p.good),
        ("1–30 days", &m.owed.days_1_30, p.blue),
        ("31–60 days", &m.owed.days_31_60, chip_colour("amber", p)),
        ("Over 60", &m.owed.over_60, p.bad),
    ];
    let square = |c: Color| row().w(8.0).h(8.0).radius(2.0).fill(c);
    let bar = m.owed_parts.iter().zip(&parts).filter(|(n, _)| **n > 0)
        .map(|(n, part)| row().key(part.0).w(0.0).grow(*n as f32).shrink().h_full().fill(part.2));
    let total = if m.owed.total.is_empty() { "$0.00" } else { &m.owed.total };
    col().key("owed-bar").w(420.0).min_w(420.0).gap(4.0)
        .child(row().w_full().child(heading("OWED BY AGE", p)).child(row().grow(1.0)).child(t(total.to_string(), BODY, p.ink)))
        .child(row().w_full().h(12.0).radius(6.0).fill(p.sunk).children(bar))
        .child(row().w_full().gap(6.0).children(parts.iter().map(|(name, amount, colour)| {
            let amount = if amount.is_empty() { "—" } else { amount };
            col().key(*name).w(0.0).grow(1.0).shrink()
                .child(row().gap(4.0).items_center().child(square(*colour)).child(cut(*name, small(), p.muted)))
                .child(cut(amount.to_string(), BODY, p.ink))
        })))
}

// ------------------------------------------------------------------ timers and lists

fn active_timers(s: &State, v: &Timers, p: &Pal) -> El {
    let d = &s.dashboard;
    let over = if v.long_count > 0 { format!(", {} over {} hours", v.long_count, v.long_hours) } else { String::new() };
    let rows = v.timers.iter().map(|x| {
        let y = &x.timer;
        let (ticket, tech) = (y.ticket_id, y.tech_id);
        let word = |w: &str| cut(w.to_string(), BODY, p.ink);
        let link = row().key("open").h(22.0).items_center().cursor(Cursor::Pointer).focusable(true).role("button").label(format!("Open timer ticket {}", y.reference))
            .child(cut(format!("{} {}", y.reference, y.title), BODY, p.accent))
            .on_press(move |s: &mut State| crate::ticket::open(s, ticket));
        let running = if y.long { format!("{} (long)", x.running) } else { x.running.clone() };
        let stop = button(format!("stop-{}", y.entry_id), "Stop", false, p).h(22.0).label(format!("Stop {}'s timer", y.tech)).on_press(move |s: &mut State| {
            s.dashboard.stopping = Some(tech);
            s.dashboard.why = TextEdit::default();
            s.error = None;
        });
        let cells = vec![word(&y.tech), word(&y.client), link, word(&y.work_type), right(t(running, if y.long { STRONG } else { BODY }, if y.long { p.bad } else { p.ink })), stop];
        (format!("timer-{}", y.entry_id), cells)
    }).collect();
    let form = d.stopping.and_then(|id| v.timers.iter().find(|x| x.timer.tech_id == id)).map(|x| {
        row().key("stop-form").w_full().gap(8.0).items_center()
            .child(t(format!("Stop {}'s timer because", x.timer.tech), BODY, p.ink))
            .child(field(&d.why, "stop-why", "Why stop", "Left running overnight", p, |s| &mut s.dashboard.why, stop).w(300.0))
            .child(button("stop-timer", "Stop timer", true, p).on_press(stop))
            .child(button("stop-cancel", "Cancel", false, p).on_press(|s: &mut State| s.dashboard.stopping = None))
    });
    let stops = (!v.stops.is_empty()).then(|| {
        let toggle = button("stops", &format!("Timers stopped by someone else ({})", v.stops.len()), false, p).on_press(|s: &mut State| s.dashboard.stops = !s.dashboard.stops);
        col().key("stops").w_full().gap(2.0).items_start()
            .child(toggle)
            .children(d.stops.then(|| v.stops.iter().enumerate().map(|(i, x)| t(x.clone(), BODY, p.muted).key(format!("stopped-{i}")).wrap())).into_iter().flatten())
    });
    card("Active timers", p)
        .child(t(format!("{} running{over}", v.timers.len()), BODY, p.muted).key("counts"))
        .children(v.timers.is_empty().then(|| empty("Nobody has a timer running.", p)))
        .children((!v.timers.is_empty()).then(|| grid(&[("Who", 130.0), ("Client", 170.0), ("Ticket", 0.0), ("Work type", 130.0), (">Running", 110.0), ("", 60.0)], rows, p)))
        .children(form)
        .children(s.error.as_deref().map(|e| banner(e, true, p)))
        .children(d.said.as_deref().map(|e| banner(e, false, p)))
        .children(stops)
}

/// The list behind a figure.
fn opened(v: &List, p: &Pal) -> El {
    let widths: Vec<f32> = (0..v.columns.len()).map(|i| {
        let longest = v.rows.iter().map(|r| r.cells.get(i).map_or(0, |c| c.chars().count())).max().unwrap_or(0).max(v.columns[i].len());
        (longest as f32 * 7.0 + 8.0).min(360.0)
    }).collect();
    let line = |cells: &[String], f: TextStyle, c: Color| {
        cells.iter().enumerate().fold(row().w_full().min_h(24.0).px(4.0).gap(12.0).items_center().border_sides([0.0, 0.0, 1.0, 0.0], p.line), |out, (i, x)| {
            let numeric = v.numeric.get(i) == Some(&true);
            let word = cut(x.clone(), f, c);
            out.child(col().w(widths.get(i).copied().unwrap_or(80.0)).shrink().child(if numeric { right(word) } else { word }))
        })
    };
    let rows = v.rows.iter().enumerate().map(|(i, r)| {
        let mut out = line(&r.cells, BODY, p.ink).key(format!("row-{i}"));
        let (ticket, client) = (r.ticket_id, r.client_id);
        if ticket.is_some() || client.is_some() {
            out = out.hover_fill(p.sunk).cursor(Cursor::Pointer).focusable(true).role("button").label(format!("Open {}", r.cells.join(" ")))
                .on_press(move |s: &mut State| match (ticket, client) {
                    (Some(id), _) => crate::ticket::open(s, id),
                    (None, id) => crate::contracts::open_on(s, id),
                });
        }
        out
    });
    col().key("dash-list").w_full().padding(10.0).gap(4.0).radius(6.0).fill(p.panel).border(1.0, p.line)
        .child(row().key("list-head").w_full().gap(12.0).items_center()
            .child(t(v.title.clone(), STRONG, p.ink))
            .child(t(format!("{} rows", v.rows.len()), BODY, p.muted))
            .child(row().grow(1.0))
            .child(t("Total", BODY, p.ink))
            .child(t(v.total.clone(), STRONG, p.ink))
            .child(button("close-list", "Close", false, p).on_press(|s: &mut State| s.dashboard.list = None)))
        .child(line(&v.columns, SMALL, p.muted).key("columns"))
        .children(rows)
}

pub fn view(s: &State, p: &Pal) -> El {
    let d = &s.dashboard;
    let failing = d.failing.iter().map(|x| {
        let id = x.id.clone();
        let open = button(format!("open-{id}"), &format!("Open {}", x.name), false, p).on_press(move |s: &mut State| {
            crate::shell::open(s, crate::Screen::Settings);
            crate::settings::open_connector(s, id.clone());
        });
        row().key(format!("failing-{}", x.id)).w_full().gap(8.0).items_center()
            .child(col().w(0.0).grow(1.0).shrink().child(banner(&format!("{} is failing. {}", x.name, x.sentence), true, p)))
            .child(open)
    });
    let timers = d.timers.as_ref().filter(|_| can(s, "action.manage_timers")).map(|v| active_timers(s, v, p));
    // A refusal shows in the timers card while a timer is being stopped.
    let refused = s.error.as_deref().filter(|_| d.stopping.is_none()).map(|e| banner(e, true, p));
    let body = d.view.as_ref().map(|v| {
        let figs = all(v);
        let pick = |ids: &[&str]| ids.iter().filter_map(|id| figs.iter().find(|f| f.id == *id).cloned()).collect::<Vec<Fig>>();
        // What matters first for this person; anything in the strip is not repeated below.
        let strip = pick(if v.today.is_some() {
            &["my_open", "my_breached", "at_risk", "new_unassigned", "unbilled", "overdue"]
        } else {
            &["unbilled", "overdue", "owed", "drafts"]
        });
        let rest = |ids: &[&str]| pick(ids).into_iter().filter(|f| !strip.iter().any(|x| x.id == f.id)).collect::<Vec<Fig>>();
        let nothing = v.today.is_none() && v.health.is_none() && v.money.is_none() && v.timesheets.is_none();
        let work = v.today.as_ref().map(|x| my_work(s, x, v.health.as_ref(), &rest(&["my_due_soon", "hours_today", "hours_week", "timesheets"]), p));
        let service = v.health.as_ref().map(|h| {
            let groups = [
                ("SLA", rest(&["breached", "met_30", "missed_30"])),
                ("NEEDS ATTENTION", rest(&["waiting_on_us", "uncharged", "stale", "due_today", "due_date_soon"])),
                ("TODAY", rest(&["opened_today", "closed_today", "updated_today"])),
                ("AVERAGES", rest(&["avg_first_response", "avg_resolve", "per_client"])),
            ];
            card("Service", p).w(0.0).grow(1.0).shrink()
                .child(board_load(h, p))
                .children(groups.into_iter().filter(|g| !g.1.is_empty()).map(|(title, list)| {
                    col().key(format!("group-{title}")).w_full().gap(4.0).child(heading(title, p)).child(row().key("stats").w_full().gap(4.0).children(list.iter().map(|f| stat(f, p))))
                }))
        });
        let money = v.money.as_ref().map(|m| {
            let list = rest(&["unbilled", "overdue", "owed", "drafts", "paid_month", "mrr", "renewals"]);
            card("Money", p).child(row().key("money").w_full().gap(12.0).items_start()
                .child(col().key("money-tiles").w(0.0).grow(1.0).shrink().child(tiles(&list, p)))
                .child(owed_bar(m, p)))
        });
        col().key("figures").w_full().gap(10.0)
            .children(nothing.then(|| empty("Your roles show nothing on the dashboard. Use the menu on the left.", p)))
            .children((!strip.is_empty()).then(|| card("Key figures", p).child(tiles(&strip, p))))
            .children((work.is_some() || service.is_some()).then(|| row().key("columns").w_full().gap(10.0).items_stretch().children(work).children(service)))
            .children(money)
    });
    let loading = (d.view.is_none() && s.error.is_none()).then(|| t("Loading…", BODY, p.muted).key("loading"));
    let page = col().key("page-body").w_full().padding(12.0).gap(10.0)
        .child(t("Dashboard", TITLE, p.ink).key("title"))
        .children(failing)
        .children(refused)
        .children(loading)
        .children(body)
        .children(timers)
        .children(d.list.as_ref().map(|v| opened(v, p)));
    col().key("dashboard").w_full().h_full().scroll(ScrollSpec::default()).child(page)
}
