//! Reports (#36): tickets, SLA, utilisation and revenue over a date range. The store gathers
//! each report's lists (its source rows) in SQL; every figure is worked out HERE from those
//! lists, so a figure always equals its list. Rules, each tested below or in the store:
//! - A range is whole days, inclusive, in the company's billing time zone; From after To is
//!   refused, and so is a range over 3 years.
//! - Tickets: opened = made in the range; finished = moved to Resolved or Closed in the range
//!   (once each); still active = opened and not resolved or closed now; by board, client and
//!   tech (assignee now, else "Unassigned"); ageing of the still active ones by age now.
//! - SLA: each clock of a ticket made in the range is met on time, breached (late, met or not)
//!   or in progress; met % = on time / (on time + breached).
//! - Utilisation: time entries starting in the range, per tech: billable and non-billable
//!   minutes and the billable share.
//! - Revenue: invoiced (finalized invoices issued in the range), credited (credit notes issued
//!   in the range), collected (payments received in the range), by client and by service (the
//!   lines of those invoices, before tax), and monthly recurring revenue on the last day.
//! - CSV: every table one after the other, a heading row each, a blank line between; a cell
//!   holding a comma, quote or line break is quoted with quotes doubled.

use crate::{fmt_money, parse_date, Cents, ClockState, Id, PriorityDef, SlaClock, StatusKind, Ts};
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReportKind {
    Tickets,
    Sla,
    Utilisation,
    Revenue,
    /// Satisfaction surveys (#42).
    Satisfaction,
    /// Assignee and team changes (#93).
    Assignments,
    /// Profit and margin by client, contract, service and project (#81).
    Profit,
}

impl ReportKind {
    pub const ALL: [ReportKind; 7] = [ReportKind::Tickets, ReportKind::Sla, ReportKind::Utilisation, ReportKind::Revenue, ReportKind::Satisfaction, ReportKind::Assignments, ReportKind::Profit];
    pub fn key(self) -> &'static str {
        match self {
            ReportKind::Tickets => "tickets",
            ReportKind::Sla => "sla",
            ReportKind::Utilisation => "utilisation",
            ReportKind::Revenue => "revenue",
            ReportKind::Satisfaction => "satisfaction",
            ReportKind::Assignments => "assignments",
            ReportKind::Profit => "profit",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            ReportKind::Tickets => "Tickets",
            ReportKind::Sla => "SLA",
            ReportKind::Utilisation => "Utilisation",
            ReportKind::Revenue => "Revenue",
            ReportKind::Satisfaction => "Satisfaction",
            ReportKind::Assignments => "Assignment changes",
            ReportKind::Profit => "Profit",
        }
    }
    pub fn hint(self) -> &'static str {
        match self {
            ReportKind::Tickets => "Volume, ageing, by board, client and tech",
            ReportKind::Sla => "Met on time and breaches by priority",
            ReportKind::Utilisation => "Billable and non-billable hours per tech",
            ReportKind::Revenue => "Invoiced, collected, recurring, by client and service",
            ReportKind::Satisfaction => "Survey scores by tech, board and client",
            ReportKind::Assignments => "Who handed what to whom, and team moves",
            ReportKind::Profit => "Revenue, cost, profit and margin by client, contract, service and project",
        }
    }
}

/// The longest range a report covers.
pub const REPORT_MAX_DAYS: i64 = 3 * 366;

/// Reads a report's From and To (inclusive) and checks them.
pub fn report_range(from: &str, to: &str) -> Result<(NaiveDate, NaiveDate), String> {
    let f = parse_date(from).map_err(|e| format!("From: {e}"))?;
    let t = parse_date(to).map_err(|e| format!("To: {e}"))?;
    if f > t {
        return Err("From is after To. Choose a From date on or before the To date.".into());
    }
    if (t - f).num_days() + 1 > REPORT_MAX_DAYS {
        return Err("A report covers at most 3 years. Choose a shorter range.".into());
    }
    Ok((f, t))
}

/// "Dec 1, 2026 to Dec 14, 2026".
pub fn report_period(f: NaiveDate, t: NaiveDate) -> String {
    format!("{} to {}", crate::fmt_date_short(f), crate::fmt_date_short(t))
}

// ---------------------------------------------------------------- what the screens show

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReportFigure {
    /// Stable id for screens and tests ("opened").
    pub id: String,
    pub label: String,
    pub value: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReportTable {
    pub id: String,
    pub title: String,
    pub columns: Vec<String>,
    /// Which columns are numbers (right-aligned).
    pub numeric: Vec<bool>,
    pub rows: Vec<Vec<String>>,
    /// The totals row, when the table has one.
    pub total: Option<Vec<String>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReportView {
    pub kind: ReportKind,
    pub title: String,
    pub from: String,
    pub to: String,
    /// "Dec 1, 2026 to Dec 14, 2026".
    pub period: String,
    pub figures: Vec<ReportFigure>,
    pub tables: Vec<ReportTable>,
    /// What the figures count, in sentences.
    pub notes: Vec<String>,
}

pub(crate) fn fig(id: &str, label: &str, value: String) -> ReportFigure {
    ReportFigure { id: id.into(), label: label.into(), value }
}

pub(crate) fn table(id: &str, title: &str, cols: &[(&str, bool)], rows: Vec<Vec<String>>, total: Option<Vec<String>>) -> ReportTable {
    ReportTable { id: id.into(), title: title.into(), columns: cols.iter().map(|c| c.0.to_string()).collect(), numeric: cols.iter().map(|c| c.1).collect(), rows, total }
}

/// "12h 05m" from minutes.
pub fn hours_text(min: i64) -> String {
    format!("{}h {:02}m", min / 60, min % 60)
}

/// A whole-percent share, half up: "67%"; None when there is nothing to share.
pub fn report_percent(part: i64, whole: i64) -> Option<i64> {
    (whole > 0).then(|| (part * 200 + whole) / (2 * whole))
}

fn pct_text(p: Option<i64>, none: &str) -> String {
    p.map(|x| format!("{x}%")).unwrap_or_else(|| none.to_string())
}

// ---------------------------------------------------------------- tickets

/// A ticket as the tickets and SLA reports list it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RepTicket {
    pub id: Id,
    pub reference: String,
    pub title: String,
    pub client: String,
    pub board: String,
    /// The assignee now, or "Unassigned".
    pub tech: String,
    pub priority_id: Id,
    /// The priority and status names as they were set (#77).
    pub priority: String,
    pub status: String,
    pub kind: StatusKind,
    pub created_at: Ts,
}

impl RepTicket {
    pub fn active(&self) -> bool {
        self.kind.is_active()
    }
}

/// The tickets report's lists: made in the range, and finished in the range.
#[derive(Debug, Clone, Default)]
pub struct TicketsData {
    pub opened: Vec<RepTicket>,
    pub finished: Vec<RepTicket>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepGroup {
    pub name: String,
    pub opened: i64,
    pub finished: i64,
}

/// Opened and finished per group (by name), largest opened first, then by name.
pub fn group_tickets(d: &TicketsData, key: impl Fn(&RepTicket) -> String) -> Vec<RepGroup> {
    let mut m: BTreeMap<String, (i64, i64)> = BTreeMap::new();
    for t in &d.opened {
        m.entry(key(t)).or_default().0 += 1;
    }
    for t in &d.finished {
        m.entry(key(t)).or_default().1 += 1;
    }
    let mut v: Vec<RepGroup> = m.into_iter().map(|(name, (opened, finished))| RepGroup { name, opened, finished }).collect();
    v.sort_by(|a, b| b.opened.cmp(&a.opened).then(b.finished.cmp(&a.finished)).then(a.name.to_lowercase().cmp(&b.name.to_lowercase())));
    v
}

/// Age buckets (label, upper bound in days, exclusive).
pub const AGE_BUCKETS: [(&str, i64); 5] = [("Under 1 day", 1), ("1 to 3 days", 3), ("3 to 7 days", 7), ("7 to 30 days", 30), ("Over 30 days", i64::MAX)];

/// Which bucket an age (seconds) falls in.
pub fn report_age_bucket(age_secs: i64) -> usize {
    let a = age_secs.max(0);
    AGE_BUCKETS.iter().position(|(_, hi)| *hi == i64::MAX || a < hi * 86_400).unwrap_or(AGE_BUCKETS.len() - 1)
}

/// The still-active tickets opened in the range, counted by age now.
pub fn report_ageing(d: &TicketsData, now: Ts) -> Vec<(String, i64)> {
    let mut n = [0i64; 5];
    for t in d.opened.iter().filter(|t| t.active()) {
        n[report_age_bucket(now - t.created_at)] += 1;
    }
    AGE_BUCKETS.iter().zip(n).map(|((l, _), c)| (l.to_string(), c)).collect()
}

pub fn tickets_view(d: &TicketsData, from: NaiveDate, to: NaiveDate, now: Ts, when: &dyn Fn(Ts) -> String) -> ReportView {
    let active = d.opened.iter().filter(|t| t.active()).count() as i64;
    let groups = |id: &str, title: &str, col: &str, g: Vec<RepGroup>| {
        let total = vec!["Total".to_string(), g.iter().map(|x| x.opened).sum::<i64>().to_string(), g.iter().map(|x| x.finished).sum::<i64>().to_string()];
        table(id, title, &[(col, false), ("Opened", true), ("Finished", true)], g.into_iter().map(|x| vec![x.name, x.opened.to_string(), x.finished.to_string()]).collect(), Some(total))
    };
    let age = report_ageing(d, now);
    let age_total = age.iter().map(|x| x.1).sum::<i64>();
    let mut list: Vec<(&RepTicket, &str)> = d.opened.iter().map(|t| (t, "Opened")).collect();
    for t in &d.finished {
        if d.opened.iter().any(|o| o.id == t.id) {
            if let Some(x) = list.iter_mut().find(|x| x.0.id == t.id) {
                x.1 = "Opened and finished";
            }
        } else {
            list.push((t, "Finished"));
        }
    }
    let rows = list
        .iter()
        .map(|(t, how)| vec![t.reference.clone(), t.title.clone(), t.client.clone(), t.board.clone(), t.tech.clone(), t.status.clone(), when(t.created_at), how.to_string()])
        .collect();
    ReportView {
        kind: ReportKind::Tickets,
        title: "Tickets".into(),
        from: crate::date_text(from),
        to: crate::date_text(to),
        period: report_period(from, to),
        figures: vec![fig("opened", "Opened", d.opened.len().to_string()), fig("finished", "Finished", d.finished.len().to_string()), fig("active", "Still active", active.to_string())],
        tables: vec![
            groups("by_board", "By board", "Board", group_tickets(d, |t| t.board.clone())),
            groups("by_client", "By client", "Client", group_tickets(d, |t| t.client.clone())),
            groups("by_tech", "By tech", "Tech", group_tickets(d, |t| t.tech.clone())),
            table("ageing", "Ageing of the still active, by age now", &[("Age", false), ("Tickets", true)], age.into_iter().map(|(l, c)| vec![l, c.to_string()]).collect(), Some(vec!["Total".into(), age_total.to_string()])),
            table("tickets", "Tickets", &[("Ticket", false), ("Title", false), ("Client", false), ("Board", false), ("Tech", false), ("Status", false), ("Made", false), ("In the range", false)], rows, None),
        ],
        notes: vec![
            "Opened: made in the range. Finished: moved to Resolved or Closed in the range, each ticket once.".into(),
            "Tech is who the ticket is assigned to now. Ageing counts the tickets opened in the range that are still active, by their age now.".into(),
        ],
    }
}

// ---------------------------------------------------------------- SLA

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SlaOutcome {
    MetOnTime,
    Breached,
    InProgress,
}

impl SlaOutcome {
    pub fn of(c: &SlaClock) -> SlaOutcome {
        if c.late {
            SlaOutcome::Breached
        } else if c.state == ClockState::Met {
            SlaOutcome::MetOnTime
        } else {
            SlaOutcome::InProgress
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            SlaOutcome::MetOnTime => "Met on time",
            SlaOutcome::Breached => "Breached",
            SlaOutcome::InProgress => "In progress",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct RepSlaRow {
    pub ticket: RepTicket,
    pub response: SlaOutcome,
    pub resolution: SlaOutcome,
}

/// (met on time, breached, in progress) of one clock over the list.
pub fn sla_counts(rows: &[RepSlaRow], resolution: bool) -> (i64, i64, i64) {
    let mut c = (0, 0, 0);
    for r in rows {
        match if resolution { r.resolution } else { r.response } {
            SlaOutcome::MetOnTime => c.0 += 1,
            SlaOutcome::Breached => c.1 += 1,
            SlaOutcome::InProgress => c.2 += 1,
        }
    }
    c
}

pub fn sla_view(rows: &[RepSlaRow], priorities: &[PriorityDef], from: NaiveDate, to: NaiveDate, when: &dyn Fn(Ts) -> String) -> ReportView {
    let (r_met, r_br, r_ip) = sla_counts(rows, false);
    let (s_met, s_br, s_ip) = sla_counts(rows, true);
    let none = "No finished clocks";
    let mut ordered: Vec<&PriorityDef> = priorities.iter().filter(|p| !p.retired || rows.iter().any(|r| r.ticket.priority_id == p.id)).collect();
    ordered.sort_by_key(|p| (p.position, p.id));
    let by_prio: Vec<Vec<String>> = ordered
        .iter()
        .map(|p| {
            let of: Vec<&RepSlaRow> = rows.iter().filter(|r| r.ticket.priority_id == p.id).collect();
            let rb = of.iter().filter(|r| r.response == SlaOutcome::Breached).count();
            let sb = of.iter().filter(|r| r.resolution == SlaOutcome::Breached).count();
            vec![p.name.clone(), of.len().to_string(), rb.to_string(), sb.to_string()]
        })
        .collect();
    let list = rows
        .iter()
        .map(|r| vec![r.ticket.reference.clone(), r.ticket.title.clone(), r.ticket.client.clone(), r.ticket.priority.clone(), when(r.ticket.created_at), r.response.label().to_string(), r.resolution.label().to_string()])
        .collect();
    ReportView {
        kind: ReportKind::Sla,
        title: "SLA".into(),
        from: crate::date_text(from),
        to: crate::date_text(to),
        period: report_period(from, to),
        figures: vec![
            fig("tickets", "Tickets made", rows.len().to_string()),
            fig("response_met", "Response met", pct_text(report_percent(r_met, r_met + r_br), none)),
            fig("resolution_met", "Resolution met", pct_text(report_percent(s_met, s_met + s_br), none)),
            fig("breached", "Tickets with a breach", rows.iter().filter(|r| r.response == SlaOutcome::Breached || r.resolution == SlaOutcome::Breached).count().to_string()),
        ],
        tables: vec![
            table(
                "clocks",
                "Clocks",
                &[("Clock", false), ("Met on time", true), ("Breached", true), ("In progress", true), ("Met", true)],
                vec![
                    vec!["Response".into(), r_met.to_string(), r_br.to_string(), r_ip.to_string(), pct_text(report_percent(r_met, r_met + r_br), "")],
                    vec!["Resolution".into(), s_met.to_string(), s_br.to_string(), s_ip.to_string(), pct_text(report_percent(s_met, s_met + s_br), "")],
                ],
                None,
            ),
            table(
                "by_priority",
                "Breaches by priority",
                &[("Priority", false), ("Tickets", true), ("Response breached", true), ("Resolution breached", true)],
                by_prio,
                Some(vec!["Total".into(), rows.len().to_string(), r_br.to_string(), s_br.to_string()]),
            ),
            table("tickets", "Tickets", &[("Ticket", false), ("Title", false), ("Client", false), ("Priority", false), ("Made", false), ("Response", false), ("Resolution", false)], list, None),
        ],
        notes: vec!["Tickets made in the range. A clock is breached when it used more than its target, met or not; met % is met on time out of met on time and breached.".into()],
    }
}

// ---------------------------------------------------------------- utilisation

#[derive(Debug, Clone, PartialEq)]
pub struct RepTime {
    pub id: Id,
    pub tech: String,
    pub reference: String,
    pub client: String,
    pub started_at: Ts,
    pub minutes: i64,
    pub billable: bool,
    pub work_type: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepTechTime {
    pub tech: String,
    pub billable: i64,
    pub non_billable: i64,
}

/// Minutes per tech, by name.
pub fn time_by_tech(rows: &[RepTime]) -> Vec<RepTechTime> {
    let mut m: BTreeMap<String, (i64, i64)> = BTreeMap::new();
    for r in rows {
        let e = m.entry(r.tech.clone()).or_default();
        if r.billable {
            e.0 += r.minutes;
        } else {
            e.1 += r.minutes;
        }
    }
    m.into_iter().map(|(tech, (billable, non_billable))| RepTechTime { tech, billable, non_billable }).collect()
}

pub fn utilisation_view(rows: &[RepTime], from: NaiveDate, to: NaiveDate, when: &dyn Fn(Ts) -> String) -> ReportView {
    let per = time_by_tech(rows);
    let (b, n): (i64, i64) = (per.iter().map(|x| x.billable).sum(), per.iter().map(|x| x.non_billable).sum());
    let t_rows = per
        .iter()
        .map(|x| vec![x.tech.clone(), hours_text(x.billable), hours_text(x.non_billable), hours_text(x.billable + x.non_billable), pct_text(report_percent(x.billable, x.billable + x.non_billable), "")])
        .collect();
    let list = rows
        .iter()
        .map(|r| vec![r.tech.clone(), when(r.started_at), r.reference.clone(), r.client.clone(), r.work_type.clone(), if r.billable { "Billable" } else { "Non-billable" }.to_string(), hours_text(r.minutes)])
        .collect();
    ReportView {
        kind: ReportKind::Utilisation,
        title: "Utilisation".into(),
        from: crate::date_text(from),
        to: crate::date_text(to),
        period: report_period(from, to),
        figures: vec![
            fig("billable", "Billable", hours_text(b)),
            fig("non_billable", "Non-billable", hours_text(n)),
            fig("total", "Total", hours_text(b + n)),
            fig("share", "Billable share", pct_text(report_percent(b, b + n), "No time")),
        ],
        tables: vec![
            table(
                "by_tech",
                "By tech",
                &[("Tech", false), ("Billable", true), ("Non-billable", true), ("Total", true), ("Billable share", true)],
                t_rows,
                Some(vec!["Total".into(), hours_text(b), hours_text(n), hours_text(b + n), pct_text(report_percent(b, b + n), "")]),
            ),
            table("entries", "Time entries", &[("Tech", false), ("Started", false), ("Ticket", false), ("Client", false), ("Work type", false), ("Kind", false), ("Time", true)], list, Some(vec!["Total".into(), String::new(), String::new(), String::new(), String::new(), String::new(), hours_text(b + n)])),
        ],
        notes: vec!["Time entries that started in the range; a running timer counts up to now. Billable is the entry's own billable mark.".into()],
    }
}

// ---------------------------------------------------------------- revenue

#[derive(Debug, Clone, PartialEq)]
pub struct RepInvoice {
    pub id: Id,
    pub number: String,
    pub client: String,
    pub issued_on: String,
    pub amount: Cents,
    pub tax: Cents,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RepCredit {
    pub number: String,
    pub client: String,
    pub invoice: String,
    pub issued_on: String,
    pub amount: Cents,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RepPayment {
    pub id: Id,
    pub client: String,
    pub received_on: String,
    pub amount: Cents,
    pub reference: String,
}

/// One invoice line, with what it bills.
#[derive(Debug, Clone, PartialEq)]
pub struct RepLine {
    pub invoice: String,
    pub client: String,
    /// The service, charge item or product it bills; "Other lines" for typed lines.
    pub item: String,
    pub amount: Cents,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RepRecurring {
    pub client: String,
    pub contract: String,
    pub monthly: Cents,
}

#[derive(Debug, Clone, Default)]
pub struct RevenueData {
    pub invoices: Vec<RepInvoice>,
    pub credits: Vec<RepCredit>,
    pub payments: Vec<RepPayment>,
    pub lines: Vec<RepLine>,
    pub recurring: Vec<RepRecurring>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RepClientMoney {
    pub client: String,
    pub invoiced: Cents,
    pub credited: Cents,
    pub collected: Cents,
}

/// Invoiced (with tax), credited and collected per client, by name.
pub fn money_by_client(d: &RevenueData) -> Vec<RepClientMoney> {
    let mut m: BTreeMap<String, RepClientMoney> = BTreeMap::new();
    fn at<'a>(m: &'a mut BTreeMap<String, RepClientMoney>, c: &str) -> &'a mut RepClientMoney {
        m.entry(c.to_string()).or_insert_with(|| RepClientMoney { client: c.to_string(), ..Default::default() })
    }
    for i in &d.invoices {
        at(&mut m, &i.client).invoiced += i.amount + i.tax;
    }
    for c in &d.credits {
        at(&mut m, &c.client).credited += c.amount;
    }
    for p in &d.payments {
        at(&mut m, &p.client).collected += p.amount;
    }
    m.into_values().collect()
}

/// Line amounts (before tax) per item, largest first.
pub fn money_by_item(d: &RevenueData) -> Vec<(String, Cents)> {
    let mut m: BTreeMap<String, Cents> = BTreeMap::new();
    for l in &d.lines {
        *m.entry(l.item.clone()).or_default() += l.amount;
    }
    let mut v: Vec<(String, Cents)> = m.into_iter().collect();
    v.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    v
}

pub struct RevenueTotals {
    pub before_tax: Cents,
    pub tax: Cents,
    pub credited: Cents,
    pub collected: Cents,
    pub mrr: Cents,
}

pub fn revenue_totals(d: &RevenueData) -> RevenueTotals {
    RevenueTotals {
        before_tax: d.invoices.iter().map(|i| i.amount).sum(),
        tax: d.invoices.iter().map(|i| i.tax).sum(),
        credited: d.credits.iter().map(|c| c.amount).sum(),
        collected: d.payments.iter().map(|p| p.amount).sum(),
        mrr: d.recurring.iter().map(|r| r.monthly).sum(),
    }
}

pub fn revenue_view(d: &RevenueData, from: NaiveDate, to: NaiveDate) -> ReportView {
    let t = revenue_totals(d);
    let m = fmt_money;
    let clients = money_by_client(d);
    let items = money_by_item(d);
    ReportView {
        kind: ReportKind::Revenue,
        title: "Revenue".into(),
        from: crate::date_text(from),
        to: crate::date_text(to),
        period: report_period(from, to),
        figures: vec![
            fig("invoiced", "Invoiced", m(t.before_tax + t.tax)),
            fig("credited", "Credited", m(t.credited)),
            fig("collected", "Collected", m(t.collected)),
            fig("mrr", "Monthly recurring revenue", m(t.mrr)),
        ],
        tables: vec![
            table(
                "by_client",
                "By client",
                &[("Client", false), ("Invoiced", true), ("Credited", true), ("Collected", true)],
                clients.iter().map(|c| vec![c.client.clone(), m(c.invoiced), m(c.credited), m(c.collected)]).collect(),
                Some(vec!["Total".into(), m(t.before_tax + t.tax), m(t.credited), m(t.collected)]),
            ),
            table(
                "by_service",
                "By service (before tax)",
                &[("Service or item", false), ("Amount", true)],
                items.iter().map(|(n, a)| vec![n.clone(), m(*a)]).collect(),
                Some(vec!["Total".into(), m(d.lines.iter().map(|l| l.amount).sum())]),
            ),
            table(
                "invoices",
                "Invoices",
                &[("Invoice", false), ("Client", false), ("Issued", false), ("Before tax", true), ("Tax", true), ("Total", true)],
                d.invoices.iter().map(|i| vec![i.number.clone(), i.client.clone(), i.issued_on.clone(), m(i.amount), m(i.tax), m(i.amount + i.tax)]).collect(),
                Some(vec!["Total".into(), String::new(), String::new(), m(t.before_tax), m(t.tax), m(t.before_tax + t.tax)]),
            ),
            table(
                "credit_notes",
                "Credit notes",
                &[("Credit note", false), ("Client", false), ("Invoice", false), ("Issued", false), ("Amount", true)],
                d.credits.iter().map(|c| vec![c.number.clone(), c.client.clone(), c.invoice.clone(), c.issued_on.clone(), m(c.amount)]).collect(),
                Some(vec!["Total".into(), String::new(), String::new(), String::new(), m(t.credited)]),
            ),
            table(
                "payments",
                "Payments",
                &[("Client", false), ("Received", false), ("Reference", false), ("Amount", true)],
                d.payments.iter().map(|p| vec![p.client.clone(), p.received_on.clone(), p.reference.clone(), m(p.amount)]).collect(),
                Some(vec!["Total".into(), String::new(), String::new(), m(t.collected)]),
            ),
            table(
                "recurring",
                "Monthly recurring revenue",
                &[("Client", false), ("Contract", false), ("Monthly", true)],
                d.recurring.iter().map(|r| vec![r.client.clone(), r.contract.clone(), m(r.monthly)]).collect(),
                Some(vec!["Total".into(), String::new(), m(t.mrr)]),
            ),
        ],
        notes: vec![
            "Invoiced: finalized invoices issued in the range, with tax. Credited: credit notes issued in the range. Collected: payments received in the range, including any part kept as credit on account.".into(),
            "By service: the lines of those invoices before tax, by the service, charge item or product they bill. Monthly recurring revenue: contracts active on the range's last day.".into(),
        ],
    }
}

// ---------------------------------------------------------------- CSV

pub(crate) fn csv_cell(s: &str) -> String {
    if s.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

/// A CSV row (cells quoted only where needed), ending in CRLF.
pub fn csv_row(cells: &[String]) -> String {
    let mut s = cells.iter().map(|c| csv_cell(c)).collect::<Vec<_>>().join(",");
    s.push_str("\r\n");
    s
}

/// #63: the ticket list inside a report (Tickets and SLA) names tickets and their titles, which
/// can carry client details: without "Tickets: view" it is left out and the counts stay.
pub const REPORT_LIST_NEEDS_TICKETS: &str = "The list of tickets is left out: it needs the permission \"Tickets: view\". The counts above include them.";

pub fn report_without_ticket_list(r: &mut ReportView) {
    let before = r.tables.len();
    r.tables.retain(|t| t.id != "tickets");
    if r.tables.len() != before {
        r.notes.push(REPORT_LIST_NEEDS_TICKETS.into());
    }
}

/// The whole report as CSV: a title line, the figures, then every table.
pub fn report_csv(r: &ReportView) -> String {
    let mut s = csv_row(&[r.title.clone(), r.period.clone()]);
    for f in &r.figures {
        s.push_str(&csv_row(&[f.label.clone(), f.value.clone()]));
    }
    for t in &r.tables {
        s.push_str("\r\n");
        s.push_str(&csv_row(&[t.title.clone()]));
        s.push_str(&csv_row(&t.columns));
        for row in &t.rows {
            s.push_str(&csv_row(row));
        }
        if let Some(tot) = &t.total {
            s.push_str(&csv_row(tot));
        }
    }
    s
}

/// "tickets-2026-12-01-to-2026-12-14".
pub fn report_file_stem(r: &ReportView) -> String {
    format!("{}-{}-to-{}", r.kind.key(), r.from, r.to)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{builtin_priority_defs, Priority, Status};

    fn d(s: &str) -> NaiveDate {
        parse_date(s).unwrap()
    }

    fn tk(id: Id, board: &str, tech: &str, status: Status, created_at: Ts) -> RepTicket {
        RepTicket { id, reference: format!("T-{id}"), title: "x".into(), client: if id % 2 == 0 { "Acme".into() } else { "Brightline".into() }, board: board.into(), tech: tech.into(), priority_id: Priority::Normal.builtin_id(), priority: "Normal".into(), status: status.label().into(), kind: StatusKind::of(status), created_at }
    }

    #[test]
    fn ranges_are_checked() {
        assert_eq!(report_range("2026-12-01", "2026-12-14").unwrap(), (d("2026-12-01"), d("2026-12-14")));
        assert!(report_range("2026-12-15", "2026-12-14").unwrap_err().contains("From is after To"));
        assert!(report_range("2020-01-01", "2026-12-14").unwrap_err().contains("3 years"));
        assert!(report_range("Dec 1", "2026-12-14").unwrap_err().starts_with("From:"));
        assert!(report_range("2026-12-14", "2026-12-14").is_ok(), "one day");
    }

    #[test]
    fn percent_rounds_half_up_and_says_when_there_is_nothing() {
        assert_eq!(report_percent(2, 3), Some(67));
        assert_eq!(report_percent(1, 8), Some(13));
        assert_eq!(report_percent(0, 5), Some(0));
        assert_eq!(report_percent(0, 0), None);
        assert_eq!(hours_text(125), "2h 05m");
    }

    #[test]
    fn ages_fall_in_their_bucket() {
        assert_eq!(report_age_bucket(0), 0);
        assert_eq!(report_age_bucket(86_399), 0);
        assert_eq!(report_age_bucket(86_400), 1);
        assert_eq!(report_age_bucket(3 * 86_400), 2);
        assert_eq!(report_age_bucket(7 * 86_400), 3);
        assert_eq!(report_age_bucket(30 * 86_400 - 1), 3);
        assert_eq!(report_age_bucket(30 * 86_400), 4);
        assert_eq!(report_age_bucket(-5), 0);
    }

    #[test]
    fn ticket_groups_add_up_to_the_lists() {
        let now = 100 * 86_400;
        let data = TicketsData {
            opened: vec![tk(1, "Helpdesk", "Robin", Status::Open, now - 3600), tk(2, "Helpdesk", "Unassigned", Status::Resolved, now - 2 * 86_400), tk(3, "Projects", "Robin", Status::New, now - 40 * 86_400)],
            finished: vec![tk(2, "Helpdesk", "Unassigned", Status::Resolved, now - 2 * 86_400), tk(9, "Alerts", "Jamie", Status::Closed, now - 90 * 86_400)],
        };
        let b = group_tickets(&data, |t| t.board.clone());
        assert_eq!(b[0], RepGroup { name: "Helpdesk".into(), opened: 2, finished: 1 });
        assert_eq!(b.iter().map(|g| g.opened).sum::<i64>(), 3);
        assert_eq!(b.iter().map(|g| g.finished).sum::<i64>(), 2);
        let a = report_ageing(&data, now);
        assert_eq!(a.iter().map(|x| x.1).collect::<Vec<_>>(), vec![1, 0, 0, 0, 1], "the resolved one is not ageing");
        let v = tickets_view(&data, d("2026-12-01"), d("2026-12-14"), now, &|_| String::new());
        assert_eq!(v.figures.iter().map(|f| f.value.as_str()).collect::<Vec<_>>(), vec!["3", "2", "2"]);
        let list = v.tables.iter().find(|t| t.id == "tickets").unwrap();
        assert_eq!(list.rows.len(), 4, "opened 3 plus one finished only");
        assert_eq!(list.rows[1][7], "Opened and finished");
        // #63: without Tickets: view the list of titles goes, the counts stay, a sentence says why.
        let mut counts_only = v.clone();
        report_without_ticket_list(&mut counts_only);
        assert!(counts_only.tables.iter().all(|t| t.id != "tickets"));
        assert_eq!(counts_only.figures, v.figures);
        assert_eq!(counts_only.tables.len(), v.tables.len() - 1, "the groups and ageing stay");
        assert!(counts_only.notes.iter().any(|n| n.contains("Tickets: view")), "{:?}", counts_only.notes);
        assert!(!counts_only.tables.iter().flat_map(|t| t.rows.iter().flatten()).any(|c| c.starts_with("T-")), "no ticket reference left");
    }

    #[test]
    fn sla_outcomes_and_met_percent() {
        let c = |state, late| SlaClock { state, target_min: 60, used_min: 0, due_at: None, met_at: None, late };
        assert_eq!(SlaOutcome::of(&c(ClockState::Met, false)), SlaOutcome::MetOnTime);
        assert_eq!(SlaOutcome::of(&c(ClockState::Met, true)), SlaOutcome::Breached);
        assert_eq!(SlaOutcome::of(&c(ClockState::Running, true)), SlaOutcome::Breached);
        assert_eq!(SlaOutcome::of(&c(ClockState::Paused, false)), SlaOutcome::InProgress);
        let row = |id, p: Priority, r, s| RepSlaRow { ticket: RepTicket { priority_id: p.builtin_id(), priority: p.label().into(), ..tk(id, "H", "R", Status::Open, 0) }, response: r, resolution: s };
        use SlaOutcome::*;
        let rows = vec![row(1, Priority::High, MetOnTime, Breached), row(2, Priority::High, Breached, InProgress), row(3, Priority::Low, MetOnTime, MetOnTime)];
        let v = sla_view(&rows, &builtin_priority_defs(), d("2026-12-01"), d("2026-12-14"), &|_| String::new());
        let f = |id: &str| v.figures.iter().find(|x| x.id == id).unwrap().value.clone();
        assert_eq!((f("response_met"), f("resolution_met"), f("breached")), ("67%".into(), "50%".into(), "2".into()));
        let prio = v.tables.iter().find(|t| t.id == "by_priority").unwrap();
        assert_eq!(prio.rows[1], vec!["High", "2", "1", "1"]);
        assert_eq!(prio.total.as_ref().unwrap(), &vec!["Total", "3", "1", "1"]);
        assert_eq!(sla_view(&[], &builtin_priority_defs(), d("2026-12-01"), d("2026-12-01"), &|_| String::new()).figures[1].value, "No finished clocks");
        let mut counts_only = v.clone();
        report_without_ticket_list(&mut counts_only);
        assert!(counts_only.tables.iter().all(|t| t.id != "tickets") && counts_only.tables.len() == 2 && counts_only.notes.len() == 2);
    }

    #[test]
    fn utilisation_per_tech_adds_up() {
        let t = |tech: &str, minutes, billable| RepTime { id: 1, tech: tech.into(), reference: "T-1".into(), client: "Acme".into(), started_at: 0, minutes, billable, work_type: "Remote support".into() };
        let rows = vec![t("Robin", 60, true), t("Robin", 30, false), t("Avery", 45, true)];
        let per = time_by_tech(&rows);
        assert_eq!(per, vec![RepTechTime { tech: "Avery".into(), billable: 45, non_billable: 0 }, RepTechTime { tech: "Robin".into(), billable: 60, non_billable: 30 }]);
        let v = utilisation_view(&rows, d("2026-12-01"), d("2026-12-14"), &|_| String::new());
        assert_eq!(v.figures.iter().map(|f| f.value.as_str()).collect::<Vec<_>>(), vec!["1h 45m", "0h 30m", "2h 15m", "78%"]);
    }

    #[test]
    fn revenue_by_client_and_service_add_up() {
        let data = RevenueData {
            invoices: vec![
                RepInvoice { id: 1, number: "INV-1".into(), client: "Acme".into(), issued_on: "2026-12-01".into(), amount: 10_000, tax: 800 },
                RepInvoice { id: 2, number: "INV-2".into(), client: "Brightline".into(), issued_on: "2026-12-02".into(), amount: 5_000, tax: 0 },
            ],
            credits: vec![RepCredit { number: "CN-1".into(), client: "Acme".into(), invoice: "INV-1".into(), issued_on: "2026-12-03".into(), amount: 1_000 }],
            payments: vec![RepPayment { id: 1, client: "Brightline".into(), received_on: "2026-12-04".into(), amount: 5_000, reference: "".into() }],
            lines: vec![
                RepLine { invoice: "INV-1".into(), client: "Acme".into(), item: "Managed workstation".into(), amount: 9_000 },
                RepLine { invoice: "INV-1".into(), client: "Acme".into(), item: "Other lines".into(), amount: 1_000 },
                RepLine { invoice: "INV-2".into(), client: "Brightline".into(), item: "Managed workstation".into(), amount: 5_000 },
            ],
            recurring: vec![RepRecurring { client: "Acme".into(), contract: "Managed".into(), monthly: 45_000 }],
        };
        let c = money_by_client(&data);
        assert_eq!(c[0], RepClientMoney { client: "Acme".into(), invoiced: 10_800, credited: 1_000, collected: 0 });
        assert_eq!(money_by_item(&data)[0], ("Managed workstation".to_string(), 14_000));
        let v = revenue_view(&data, d("2026-12-01"), d("2026-12-14"));
        assert_eq!(v.figures.iter().map(|f| f.value.as_str()).collect::<Vec<_>>(), vec!["$158.00", "$10.00", "$50.00", "$450.00"]);
    }

    #[test]
    fn csv_quotes_only_what_needs_it() {
        assert_eq!(csv_row(&["a".into(), "b, c".into(), "say \"hi\"".into(), "two\nlines".into()]), "a,\"b, c\",\"say \"\"hi\"\"\",\"two\nlines\"\r\n");
        let v = utilisation_view(&[], d("2026-12-01"), d("2026-12-14"), &|_| String::new());
        let s = report_csv(&v);
        assert!(s.starts_with("Utilisation,Dec 1, 2026 to Dec 14, 2026\r\n") || s.starts_with("Utilisation,\"Dec 1, 2026 to Dec 14, 2026\"\r\n"), "{s}");
        assert!(s.contains("\r\nBy tech\r\nTech,Billable,Non-billable,Total,Billable share\r\n"));
        assert_eq!(report_file_stem(&v), "utilisation-2026-12-01-to-2026-12-14");
    }
}
