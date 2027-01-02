//! Recurring tickets (#53): schedules per client that the server's own beat opens.

use super::*;

impl Server {
    /// Recurring tickets due now are opened (the beat calls this every 30 seconds).
    pub fn open_recurring_tickets(&self, now: Ts) -> usize {
        let n = lk(&self.desk).run_recurring_tickets_due(now).map(|v| v.len()).unwrap_or(0);
        if n > 0 {
            self.publish("");
        }
        n
    }
}

#[derive(Serialize)]
pub(crate) struct RecurringTicketView {
    item: RecurringTicket,
    /// "Every month on day 1".
    schedule: String,
    /// "Jan 1, 2027", or "Off".
    next: String,
    /// The latest occurrence's note ("Opened T-004901."), with its date.
    last: Option<String>,
    /// The latest ticket it opened.
    last_ticket_id: Option<Id>,
}

#[derive(Serialize)]
pub(crate) struct RepeatChoice {
    key: Repeat,
    label: &'static str,
}

#[derive(Serialize)]
pub(crate) struct RecurringTicketsView {
    items: Vec<RecurringTicketView>,
    repeats: Vec<RepeatChoice>,
    weekdays: Vec<&'static str>,
    /// Today in the billing time zone ("2026-12-14"): a new schedule starts here.
    today: String,
}

pub(crate) fn recurring_tickets(s: &Ctx, client_id: Option<Id>) -> R<RecurringTicketsView> {
    let d = s.desk()?;
    let today = d.today(now())?;
    let mut items = vec![];
    for r in d.recurring_tickets(client_id)? {
        let runs = d.recurring_ticket_runs(r.id)?;
        let latest = runs.first();
        // Today's occurrence is not the next one once it has been handled.
        let from = latest.and_then(|x| parse_date(&x.occurs_on).ok()).and_then(|d| d.succ_opt()).map_or(today, |d| d.max(today));
        items.push(RecurringTicketView {
            schedule: fmt_schedule(&r),
            next: if r.enabled { next_occurrence(&r, from).map(fmt_date_short).unwrap_or_default() } else { "Off".into() },
            last: latest.map(|x| format!("{}: {}", parse_date(&x.occurs_on).map(fmt_date_short).unwrap_or_default(), x.note)),
            last_ticket_id: runs.iter().find_map(|x| x.ticket_id),
            item: r,
        });
    }
    Ok(RecurringTicketsView {
        items,
        repeats: Repeat::ALL.iter().map(|r| RepeatChoice { key: *r, label: r.label() }).collect(),
        weekdays: WEEKDAY_NAMES.to_vec(),
        today: date_text(today),
    })
}

pub(crate) fn save_recurring_ticket(s: &Ctx, item: RecurringTicket) -> R<Id> {
    s.access()?.require(Permission::Can(Area::TicketSetup, if item.id == 0 { Verb::Create } else { Verb::Edit }))?;
    s.desk()?.save_recurring_ticket(&item)
}

pub(crate) fn delete_recurring_ticket(s: &Ctx, id: Id) -> R<()> {
    s.desk()?.delete_recurring_ticket(id)
}

pub(crate) fn recurring_ticket_runs(s: &Ctx, id: Id) -> R<Vec<RecurringTicketRun>> {
    s.desk()?.recurring_ticket_runs(id)
}
