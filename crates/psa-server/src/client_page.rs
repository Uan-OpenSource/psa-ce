//! The client summary page (#22): thin views over `Desk::client_summary`.

use super::*;
use invoices::ageing_row;

#[derive(Serialize)]
pub(crate) struct SummaryTicket {
    id: Id,
    reference: String,
    title: String,
    age: String,
    late: bool,
}

#[derive(Serialize)]
pub(crate) struct SummaryContract {
    id: Id,
    name: String,
    monthly: String,
    ends: String,
}

#[derive(Serialize)]
pub(crate) struct ClientSummaryView {
    client: Client,
    /// What this person's roles let the page show (#46): tickets, the money panel (owed and
    /// unbilled), contracts. Hidden parts come back empty.
    show_tickets: bool,
    show_money: bool,
    show_contracts: bool,
    open: i64,
    overdue: i64,
    oldest: Vec<SummaryTicket>,
    late: Vec<SummaryTicket>,
    owed: AgeingRow,
    unbilled_hours: String,
    unbilled_amount: String,
    uncovered_hours: String,
    unbilled_pieces: i64,
    contracts: Vec<SummaryContract>,
    contacts: Vec<Contact>,
    locations: Vec<Location>,
}

fn ticket(t: &TicketRow) -> SummaryTicket {
    SummaryTicket { id: t.id, reference: t.reference.clone(), title: t.title.clone(), age: fmt_minutes(t.age_min), late: is_late(t) }
}

pub(crate) fn client_summary(s: &Ctx, client_id: Id) -> R<ClientSummaryView> {
    let a = s.access()?;
    let (show_tickets, show_money, show_contracts) = (a.view(Area::Tickets), a.view(Area::DashboardMoney), a.view(Area::Contracts));
    let d = s.desk()?;
    let mut x = d.client_summary(client_id, now())?;
    if !show_tickets {
        x.tickets = TicketsSummary::default();
    }
    if !show_money {
        x.owed = Ageing::default();
        x.unbilled = UnbilledSummary::default();
    }
    if !show_contracts {
        x.contracts.clear();
    }
    Ok(ClientSummaryView {
        show_tickets,
        show_money,
        show_contracts,
        open: x.tickets.open,
        overdue: x.tickets.overdue,
        oldest: x.tickets.oldest.iter().map(ticket).collect(),
        late: x.tickets.late.iter().map(ticket).collect(),
        owed: ageing_row(client_id, x.client.name.clone(), &x.owed),
        unbilled_hours: format!("{} h", fmt_hours(x.unbilled.minutes)),
        unbilled_amount: fmt_money(x.unbilled.amount),
        uncovered_hours: format!("{} h", fmt_hours(x.unbilled.uncovered_minutes)),
        unbilled_pieces: x.unbilled.pieces,
        contracts: x
            .contracts
            .iter()
            .map(|c| SummaryContract {
                id: c.id,
                name: c.name.clone(),
                monthly: if show_money { fmt_money(c.monthly()) } else { String::new() },
                ends: c.end_on.as_deref().and_then(|e| parse_date(e).ok()).map(fmt_date_short).unwrap_or_else(|| "No end date".into()),
            })
            .collect(),
        contacts: x.contacts,
        locations: x.locations,
        client: x.client,
    })
}

pub(crate) fn save_location(s: &Ctx, location: Location) -> R<Id> {
    let d = s.desk()?;
    if location.id == 0 {
        d.add_location(&location)
    } else {
        d.update_location(&location).map(|_| location.id)
    }
}

pub(crate) fn set_client_notes(s: &Ctx, client_id: Id, notes: String) -> R<()> {
    s.desk()?.set_client_notes(client_id, &notes)
}
