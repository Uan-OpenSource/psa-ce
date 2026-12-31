//! The dashboard (#47): thin views over the store's figures. Which sections someone sees comes
//! from their permissions, decided here per call; the money lists are refused by the guard too.

use super::*;
use invoices::ageing_row;

#[derive(Serialize)]
pub(crate) struct DashTicket {
    id: Id,
    reference: String,
    title: String,
    client: String,
    /// "Respond 2h 05m", "Resolve late 30m", or empty.
    sla: String,
    overdue: bool,
    /// Age, or how long it has waited on us.
    age: String,
}

fn dash_ticket(r: &TicketRow, now: Ts, age_min: i64) -> DashTicket {
    DashTicket {
        id: r.id,
        reference: r.reference.clone(),
        title: r.title.clone(),
        client: r.client_name.clone(),
        sla: sla_cell(r.sla_due_at, r.sla_kind, now),
        overdue: r.overdue,
        age: fmt_minutes(age_min),
    }
}

#[derive(Serialize)]
pub(crate) struct TodayView {
    my_open: i64,
    my_breached: i64,
    my_due_soon: i64,
    my_top: Vec<DashTicket>,
    timer: Option<TimerView>,
    minutes_today: i64,
    minutes_week: i64,
    /// "1.50 h".
    hours_today: String,
    hours_week: String,
    new_unassigned: i64,
    /// Whether this person logs time (the timer and hours show only then).
    logs_time: bool,
}

#[derive(Serialize)]
pub(crate) struct HealthView {
    priorities: Vec<RowChoice>,
    boards: Vec<BoardLoad>,
    at_risk: i64,
    breached: i64,
    resolved_30: i64,
    met_30: i64,
    missed_30: i64,
    /// "87%", or "No tickets resolved".
    met_text: String,
    waiting_on_us: i64,
    /// Tickets with billable time nothing will bill (#50).
    uncharged: i64,
    waiting_top: Vec<DashTicket>,
    /// Operations (#59).
    ops: OpsView,
}

/// Today's flow, due dates, stale tickets and the 30-day averages (#59).
#[derive(Serialize)]
pub(crate) struct OpsView {
    opened_today: i64,
    closed_today: i64,
    updated_today: i64,
    due_today: i64,
    due_date_soon: i64,
    stale: i64,
    stale_days: i64,
    responded_30: i64,
    /// "1h 25m", or "None answered".
    avg_first_response: String,
    resolved_30: i64,
    avg_resolve: String,
    active_clients: i64,
    active_tickets: i64,
    /// "2.3", or "0".
    per_client: String,
}

#[derive(Serialize)]
pub(crate) struct MoneyView {
    unbilled_hours: String,
    unbilled_amount: String,
    drafts: i64,
    drafts_total: String,
    owed: AgeingRow,
    /// The same ageing in cents (current, 1-30, 31-60, over 60), for the ageing bar (#65).
    owed_parts: Vec<i64>,
    /// Overdue invoices (#57): what they owe and how many.
    overdue: String,
    overdue_invoices: i64,
    paid_month: String,
    paid_month_count: i64,
    mrr: String,
    mrr_contracts: i64,
    /// Contracts renewing in the next 90 days (#35).
    renewals: i64,
}

#[derive(Serialize)]
pub(crate) struct DashboardView {
    /// Today and Service health need "Tickets: view"; Money needs "Money figures: view".
    today: Option<TodayView>,
    health: Option<HealthView>,
    money: Option<MoneyView>,
    /// Timesheets waiting for approval (#29), for people who approve them.
    timesheets: Option<i64>,
    me: Id,
}

pub(crate) fn dashboard(s: &Ctx) -> R<DashboardView> {
    let a = s.access()?;
    let me = s.user_id()?;
    let d = s.desk()?;
    let t = now();
    let today = if a.view(Area::Tickets) {
        let x = d.dashboard_today(me, t)?;
        Some(TodayView {
            my_open: x.my_open,
            my_breached: x.my_breached,
            my_due_soon: x.my_due_soon,
            my_top: x.my_top.iter().map(|r| dash_ticket(r, t, r.age_min)).collect(),
            timer: x.timer.map(|(ticket_id, reference, started_at)| TimerView { ticket_id, reference, started_at }),
            minutes_today: x.minutes_today,
            minutes_week: x.minutes_week,
            hours_today: format!("{} h", fmt_hours(x.minutes_today)),
            hours_week: format!("{} h", fmt_hours(x.minutes_week)),
            new_unassigned: x.new_unassigned,
            logs_time: a.can(Permission::Can(Area::Time, Verb::Create)),
        })
    } else {
        None
    };
    let health = if a.view(Area::Tickets) {
        let x = d.dashboard_health(t)?;
        Some(HealthView {
            priorities: x.priorities.iter().map(|p| RowChoice { key: p.id, label: p.name.clone(), colour: p.colour.clone() }).collect(),
            met_text: x.met_percent.map(|p| format!("{p}%")).unwrap_or_else(|| "No tickets resolved".into()),
            waiting_top: x.waiting_top.iter().map(|(r, since)| dash_ticket(r, t, (t - since).max(0) / 60)).collect(),
            boards: x.boards,
            at_risk: x.at_risk,
            breached: x.breached,
            resolved_30: x.resolved_30,
            met_30: x.met_30,
            missed_30: x.missed_30,
            waiting_on_us: x.waiting_on_us,
            uncharged: x.uncharged,
            ops: OpsView {
                opened_today: x.opened_today,
                closed_today: x.closed_today,
                updated_today: x.updated_today,
                due_today: x.due_today,
                due_date_soon: x.due_date_soon,
                stale: x.stale,
                stale_days: x.stale_days,
                responded_30: x.responded_30,
                avg_first_response: x.avg_first_response_min.map(fmt_minutes).unwrap_or_else(|| "None answered".into()),
                resolved_30: x.resolved_30,
                avg_resolve: x.avg_resolve_min.map(fmt_minutes).unwrap_or_else(|| "None resolved".into()),
                active_clients: x.active_clients,
                active_tickets: x.active_tickets,
                per_client: x.per_client_tenths.map(|t| format!("{}.{}", t / 10, t % 10)).unwrap_or_else(|| "0".into()),
            },
        })
    } else {
        None
    };
    let money = if a.view(Area::DashboardMoney) {
        let x = d.dashboard_money(t)?;
        Some(MoneyView {
            unbilled_hours: format!("{} h", fmt_hours(x.unbilled_minutes)),
            unbilled_amount: fmt_money(x.unbilled_amount),
            drafts: x.drafts,
            drafts_total: fmt_money(x.drafts_total),
            owed: ageing_row(0, String::new(), &x.owed),
            owed_parts: vec![x.owed.current, x.owed.days_1_30, x.owed.days_31_60, x.owed.over_60],
            overdue: fmt_money(x.overdue),
            overdue_invoices: x.overdue_invoices,
            paid_month: fmt_money(x.paid_month),
            paid_month_count: x.paid_month_count,
            mrr: fmt_money(x.mrr),
            mrr_contracts: x.mrr_contracts,
            renewals: x.renewals,
        })
    } else {
        None
    };
    let timesheets = if a.can(Permission::Do(Action::ApproveTimesheets)) { Some(d.timesheets_to_approve(t)?.len() as i64) } else { None };
    Ok(DashboardView { today, health, money, timesheets, me })
}

/// A list a money or time figure opens: its rows as text, and the total they add up to.
#[derive(Serialize)]
pub(crate) struct DashList {
    pub(crate) title: String,
    pub(crate) columns: Vec<String>,
    /// Which columns are numbers (right aligned).
    pub(crate) numeric: Vec<bool>,
    pub(crate) rows: Vec<DashListRow>,
    pub(crate) total: String,
}

#[derive(Serialize)]
pub(crate) struct DashListRow {
    cells: Vec<String>,
    /// Opens this ticket, or this client's contracts, when clicked.
    ticket_id: Option<Id>,
    client_id: Option<Id>,
}

impl DashListRow {
    pub(crate) fn new(cells: Vec<String>, ticket_id: Option<Id>, client_id: Option<Id>) -> DashListRow {
        DashListRow { cells, ticket_id, client_id }
    }
}

#[derive(Deserialize, Clone, Copy)]
#[serde(rename_all = "snake_case")]
pub(crate) enum TimePeriod {
    Today,
    Week,
}

/// Clients with active tickets and how many (the list behind tickets per active client, #59).
pub(crate) fn dashboard_client_load(s: &Ctx) -> R<DashList> {
    let rows = s.desk()?.active_client_loads()?;
    let n: i64 = rows.iter().map(|r| r.active).sum();
    Ok(DashList {
        title: "Active tickets by client".into(),
        columns: vec!["Client".into(), "Active tickets".into()],
        numeric: vec![false, true],
        rows: rows.iter().map(|r| DashListRow { cells: vec![r.client.clone(), r.active.to_string()], ticket_id: None, client_id: Some(r.client_id) }).collect(),
        total: format!("{n} tickets, {} clients", rows.len()),
    })
}

pub(crate) fn stale_days(s: &Ctx) -> R<i64> {
    s.desk()?.stale_days()
}

pub(crate) fn set_stale_days(s: &Ctx, days: i64) -> R<()> {
    s.desk()?.set_stale_days(days)
}

/// My time entries today or this week (the list behind the hours figures).
pub(crate) fn dashboard_time(s: &Ctx, period: TimePeriod) -> R<DashList> {
    let me = s.user_id()?;
    let d = s.desk()?;
    let t = now();
    let x = d.dashboard_today(me, t)?;
    let (from, title) = match period {
        TimePeriod::Today => (x.day_start, "My time today"),
        TimePeriod::Week => (x.week_start, "My time this week"),
    };
    let rows = d.time_list(me, from, t)?;
    let total: i64 = rows.iter().map(|r| r.minutes).sum();
    Ok(DashList {
        title: title.into(),
        columns: vec!["Started".into(), "Ticket".into(), "Title".into(), "Work type".into(), "Billable".into(), "Time".into()],
        numeric: vec![false, false, false, false, false, true],
        rows: rows
            .iter()
            .map(|r| DashListRow {
                cells: vec![
                    short_local(r.started_at, t),
                    r.reference.clone(),
                    r.title.clone(),
                    r.work_type.clone().unwrap_or_else(|| "No type".into()),
                    if r.billable { "Yes".into() } else { "No".into() },
                    format!("{}{}", fmt_minutes(r.minutes), if r.running { " (running)" } else { "" }),
                ],
                ticket_id: Some(r.ticket_id),
                client_id: None,
            })
            .collect(),
        total: format!("{} h", fmt_hours(total)),
    })
}

pub(crate) fn dashboard_unbilled(s: &Ctx) -> R<DashList> {
    let rows = s.desk()?.unbilled_by_client(now())?;
    let (m, a): (i64, Cents) = rows.iter().fold((0, 0), |(m, a), r| (m + r.minutes, a + r.amount));
    Ok(DashList {
        title: "Unbilled time by client".into(),
        columns: vec!["Client".into(), "Pieces".into(), "Hours".into(), "Amount".into()],
        numeric: vec![false, true, true, true],
        rows: rows
            .iter()
            .map(|r| DashListRow { cells: vec![r.client.clone(), r.pieces.to_string(), fmt_hours(r.minutes), fmt_money(r.amount)], ticket_id: None, client_id: Some(r.client_id) })
            .collect(),
        total: format!("{} h, {}", fmt_hours(m), fmt_money(a)),
    })
}

pub(crate) fn dashboard_paid(s: &Ctx) -> R<DashList> {
    let rows = s.desk()?.payments_this_month(now())?;
    let sum: Cents = rows.iter().map(|r| r.amount).sum();
    Ok(DashList {
        title: "Paid this month".into(),
        columns: vec!["Received".into(), "Client".into(), "Invoice".into(), "Method".into(), "Amount".into()],
        numeric: vec![false, false, false, false, true],
        rows: rows
            .iter()
            .map(|r| DashListRow {
                cells: vec![r.received_on.clone(), r.client.clone(), r.invoice_number.clone(), r.method.label().into(), fmt_money(r.amount)],
                ticket_id: None,
                client_id: None,
            })
            .collect(),
        total: fmt_money(sum),
    })
}

pub(crate) fn dashboard_mrr(s: &Ctx) -> R<DashList> {
    let rows = s.desk()?.recurring(now())?;
    let sum: Cents = rows.iter().map(|r| r.monthly).sum();
    Ok(DashList {
        title: "Monthly recurring revenue (contracts active today)".into(),
        columns: vec!["Client".into(), "Contract".into(), "Monthly".into()],
        numeric: vec![false, false, true],
        rows: rows.iter().map(|r| DashListRow { cells: vec![r.client.clone(), r.name.clone(), fmt_money(r.monthly)], ticket_id: None, client_id: Some(r.client_id) }).collect(),
        total: fmt_money(sum),
    })
}
