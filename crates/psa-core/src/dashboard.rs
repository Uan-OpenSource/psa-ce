//! The dashboard (#47): the first screen after sign-in. Three sections, each shown only to roles
//! that may see it: Today (the signed-in person's work), Service health and Money. Every figure
//! opens the list behind it, and the store's tests check each figure equals that list's count or
//! sum. The rules for which tickets belong to a figure live here.

use crate::{Ageing, Cents, ClockState, Id, PriorityDef, SlaClock, SlaClocks, TicketRow, Ts};
use serde::{Deserialize, Serialize};

/// A set of tickets a dashboard figure opens in the queue.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TicketSet {
    /// A running SLA clock is past its deadline.
    Breached,
    /// A running SLA clock has used 70% or more of its target and is not late yet.
    AtRisk,
    /// The nearer running deadline falls in the next `DUE_SOON_SECS`.
    DueSoon,
    /// New and nobody's.
    NewUnassigned,
    /// Active and waiting on us (not on the client).
    WaitingOnUs,
    /// Resolved or closed in the last `SLA_WINDOW_DAYS` days.
    Resolved30,
    /// Of those, the ones that met both their response and resolution targets.
    Met30,
    /// Of those, the ones that missed either target.
    Missed30,
    /// Billable time from the last 90 days that nothing will bill (#50), any status.
    Uncharged,
    /// Made today (billing time zone), any status (#59).
    OpenedToday,
    /// Resolved or closed today (their last move out of the active statuses was today).
    ClosedToday,
    /// Changed today, any status.
    UpdatedToday,
    /// Active with a due date today.
    DueToday,
    /// Active with a due date in the next `DUE_DATE_SOON_DAYS` days (from now).
    DueDateSoon,
    /// Active with no change in the stale setting's days or more.
    Stale,
    /// Made in the last `SLA_WINDOW_DAYS` days and answered: the tickets behind the average
    /// first response.
    Responded30,
}

impl TicketSet {
    pub fn label(self) -> &'static str {
        match self {
            TicketSet::Breached => "SLA breached",
            TicketSet::AtRisk => "SLA at risk",
            TicketSet::DueSoon => "Due in the next 4 hours",
            TicketSet::NewUnassigned => "New and unassigned",
            TicketSet::WaitingOnUs => "Waiting on us",
            TicketSet::Resolved30 => "Resolved in the last 30 days",
            TicketSet::Met30 => "Met SLA, last 30 days",
            TicketSet::Missed30 => "Missed SLA, last 30 days",
            TicketSet::Uncharged => "Time not charged",
            TicketSet::OpenedToday => "Opened today",
            TicketSet::ClosedToday => "Resolved or closed today",
            TicketSet::UpdatedToday => "Updated today",
            TicketSet::DueToday => "Due today",
            TicketSet::DueDateSoon => "Due in the next 3 days",
            TicketSet::Stale => "No update for days (stale)",
            TicketSet::Responded30 => "Answered, made in the last 30 days",
        }
    }
    /// Sets of finished tickets (the queue's "active only" default does not apply).
    pub fn finished(self) -> bool {
        matches!(self, TicketSet::Resolved30 | TicketSet::Met30 | TicketSet::Missed30 | TicketSet::ClosedToday)
    }
    /// Sets that take tickets of every status (work done is often resolved before it is charged).
    pub fn any_status(self) -> bool {
        matches!(self, TicketSet::Uncharged | TicketSet::OpenedToday | TicketSet::UpdatedToday | TicketSet::Responded30)
    }
}

pub const AT_RISK_PERCENT: i64 = 70;
pub const DUE_SOON_SECS: Ts = 4 * 3600;
pub const SLA_WINDOW_DAYS: i64 = 30;
/// "Due soon" by due date (#59): the next three days.
pub const DUE_DATE_SOON_DAYS: i64 = 3;
/// A ticket with no change for this many days is stale, unless the setting says otherwise.
pub const STALE_DAYS_DEFAULT: i64 = 3;

pub fn validate_stale_days(days: i64) -> Result<(), String> {
    if !(1..=90).contains(&days) {
        return Err("A ticket goes stale after 1 to 90 days without an update.".into());
    }
    Ok(())
}

/// Whole minutes on average, or None when there is nothing to average.
pub fn average(values: &[i64]) -> Option<i64> {
    (!values.is_empty()).then(|| {
        let n = values.len() as i64;
        let s: i64 = values.iter().sum();
        (s * 2 + n) / (n * 2)
    })
}

/// Active tickets per client that has any, in tenths (23 is 2.3); None with no active tickets.
pub fn per_client_tenths(tickets: i64, clients: i64) -> Option<i64> {
    (clients > 0).then(|| (tickets * 20 + clients) / (clients * 2))
}
/// Tickets shown in a dashboard short list.
pub const DASH_TOP: usize = 5;

/// A running clock that has used 70% of its target or more and is not late yet.
pub fn clock_at_risk(c: &SlaClock) -> bool {
    c.state == ClockState::Running && !c.late && c.target_min > 0 && c.used_min * 100 >= c.target_min * AT_RISK_PERCENT
}

pub fn ticket_at_risk(c: &SlaClocks) -> bool {
    let late = |k: &SlaClock| k.state == ClockState::Running && k.late;
    !late(&c.response) && !late(&c.resolution) && (clock_at_risk(&c.response) || clock_at_risk(&c.resolution))
}

/// Met both targets (a finished ticket's clocks are both met; a late one missed).
pub fn ticket_met_sla(c: &SlaClocks) -> bool {
    [c.response, c.resolution].iter().all(|k| k.state == ClockState::Met && !k.late)
}

/// Whole percent, rounded half up; None when there is nothing to count.
pub fn percent(part: i64, whole: i64) -> Option<i64> {
    (whole > 0).then(|| (part * 200 + whole) / (whole * 2))
}

/// The Monday starting the week of `date`.
pub fn week_start(date: chrono::NaiveDate) -> chrono::NaiveDate {
    use chrono::Datelike;
    date - chrono::Duration::days(date.weekday().num_days_from_monday() as i64)
}

/// Today: the signed-in person's work.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TodayFigures {
    /// Active tickets assigned to me.
    pub my_open: i64,
    pub my_breached: i64,
    pub my_due_soon: i64,
    /// My open tickets, overdue and due soonest first (at most `DASH_TOP`).
    pub my_top: Vec<TicketRow>,
    /// My running timer: the ticket and when it started.
    pub timer: Option<(Id, String, Ts)>,
    /// My time that started today and this week (Monday on), billing time zone.
    pub minutes_today: i64,
    pub minutes_week: i64,
    pub day_start: Ts,
    pub week_start: Ts,
    pub new_unassigned: i64,
}

/// Active tickets on one board by priority.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BoardLoad {
    pub board_id: Id,
    pub board_name: String,
    /// In the order of `HealthFigures::priorities` (the active priority rows, most urgent first).
    pub by_priority: Vec<i64>,
    pub total: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HealthFigures {
    pub priorities: Vec<PriorityDef>,
    pub boards: Vec<BoardLoad>,
    pub at_risk: i64,
    pub breached: i64,
    pub resolved_30: i64,
    pub met_30: i64,
    pub missed_30: i64,
    pub met_percent: Option<i64>,
    pub waiting_on_us: i64,
    /// Tickets with billable time nothing will bill (#50).
    pub uncharged: i64,
    /// Waiting on us longest first, with when the wait began (at most `DASH_TOP`).
    pub waiting_top: Vec<(TicketRow, Ts)>,
    /// Operations (#59): today's flow, due dates, stale tickets and the 30-day averages.
    pub opened_today: i64,
    pub closed_today: i64,
    pub updated_today: i64,
    pub due_today: i64,
    pub due_date_soon: i64,
    pub stale: i64,
    pub stale_days: i64,
    pub responded_30: i64,
    /// Average minutes from made to first response, tickets made in the last 30 days.
    pub avg_first_response_min: Option<i64>,
    /// Average minutes from made to resolved, tickets finished in the last 30 days.
    pub avg_resolve_min: Option<i64>,
    pub active_clients: i64,
    pub active_tickets: i64,
    pub per_client_tenths: Option<i64>,
}

/// One client's active tickets (the list behind tickets per active client).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ClientLoad {
    pub client_id: Id,
    pub client: String,
    pub active: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MoneyFigures {
    /// Billable time not yet on an invoice (covered time at its contract rate).
    pub unbilled_minutes: i64,
    pub unbilled_amount: Cents,
    pub drafts: i64,
    pub drafts_total: Cents,
    pub owed: Ageing,
    /// Finalized invoices past their due date and what they still owe (#57).
    pub overdue: Cents,
    pub overdue_invoices: i64,
    /// Payments received this month (billing time zone).
    pub paid_month: Cents,
    pub paid_month_count: i64,
    /// The fixed monthly fees of the contracts active today.
    pub mrr: Cents,
    pub mrr_contracts: i64,
    /// Contracts renewing, ending or due a review in the next 90 days (#35).
    pub renewals: i64,
}

/// Unbilled work of one client (the list behind the unbilled figure).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UnbilledByClient {
    pub client_id: Id,
    pub client: String,
    pub pieces: i64,
    pub minutes: i64,
    pub amount: Cents,
}

/// A payment received (the list behind "paid this month").
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PaymentRow {
    pub id: Id,
    pub client: String,
    pub invoice_id: Id,
    pub invoice_number: String,
    pub received_on: String,
    pub amount: Cents,
    pub method: crate::PaymentMethod,
}

/// A contract active today and its monthly fixed fees (the list behind MRR).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RecurringRow {
    pub contract_id: Id,
    pub client_id: Id,
    pub client: String,
    pub name: String,
    pub monthly: Cents,
}

/// One time entry (the list behind hours today and this week).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TimeRow {
    pub id: Id,
    pub ticket_id: Id,
    pub reference: String,
    pub title: String,
    pub started_at: Ts,
    pub minutes: i64,
    pub billable: bool,
    pub work_type: Option<String>,
    pub running: bool,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::day_start;

    fn clock(state: ClockState, used: i64, target: i64, late: bool) -> SlaClock {
        SlaClock { state, target_min: target, used_min: used, due_at: None, met_at: None, late }
    }

    #[test]
    fn at_risk_is_seventy_percent_of_a_running_clock_not_yet_late() {
        let met = clock(ClockState::Met, 10, 60, false);
        assert!(!clock_at_risk(&clock(ClockState::Running, 41, 60, false)));
        assert!(clock_at_risk(&clock(ClockState::Running, 42, 60, false)), "70% exactly");
        assert!(!clock_at_risk(&clock(ClockState::Running, 70, 60, true)), "late is breached, not at risk");
        assert!(!clock_at_risk(&clock(ClockState::Paused, 50, 60, false)), "a paused clock is not running out");
        assert!(ticket_at_risk(&SlaClocks { response: met, resolution: clock(ClockState::Running, 200, 240, false) }));
        assert!(!ticket_at_risk(&SlaClocks { response: clock(ClockState::Running, 70, 60, true), resolution: clock(ClockState::Running, 200, 240, false) }), "breached counts as breached");
        assert!(ticket_met_sla(&SlaClocks { response: met, resolution: met }));
        assert!(!ticket_met_sla(&SlaClocks { response: met, resolution: clock(ClockState::Met, 300, 240, true) }));
    }

    #[test]
    fn averages_round_half_up_and_say_none_when_empty() {
        assert_eq!(average(&[]), None);
        assert_eq!(average(&[10, 11]), Some(11), "10.5 rounds up");
        assert_eq!(average(&[60, 120, 180]), Some(120));
        assert_eq!(per_client_tenths(7, 3), Some(23), "2.33 is 2.3");
        assert_eq!(per_client_tenths(0, 0), None);
        assert!(validate_stale_days(0).is_err() && validate_stale_days(91).is_err() && validate_stale_days(3).is_ok());
        assert!(TicketSet::ClosedToday.finished() && TicketSet::OpenedToday.any_status() && !TicketSet::Stale.any_status());
    }

    #[test]
    fn percent_and_day_bounds() {
        assert_eq!(percent(2, 3), Some(67));
        assert_eq!(percent(1, 8), Some(13), "12.5 rounds up");
        assert_eq!(percent(0, 0), None);
        let d = chrono::NaiveDate::from_ymd_opt(2026, 12, 16).unwrap(); // a Wednesday
        assert_eq!(week_start(d), chrono::NaiveDate::from_ymd_opt(2026, 12, 14).unwrap());
        // Midnight in New York is 05:00 UTC in December.
        assert_eq!(day_start("America/New_York", d), 1_797_397_200);
        assert_eq!(day_start("Nowhere/Else", d) % 86_400, 0);
    }
}
