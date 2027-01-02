//! The client summary page (#22): one client at a glance. The pieces come from the store; the
//! rules for adding them up live here.

use crate::billing::*;
use crate::invoice::*;
use crate::{Client, Contact, Id, TicketRow};
use serde::{Deserialize, Serialize};

/// A site the MSP works at for a client (head office, warehouse).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Location {
    pub id: Id,
    pub client_id: Id,
    pub name: String,
    /// Several lines.
    pub address: String,
}

pub const CLIENT_NOTES_MAX: usize = 4_000;

pub fn validate_location(l: &Location) -> Result<(), String> {
    crate::validate_name("location", &l.name)?;
    if l.address.lines().count() > 6 || l.address.chars().count() > 400 {
        return Err("Keep the address to six short lines.".into());
    }
    Ok(())
}

pub fn validate_client_notes(notes: &str) -> Result<(), String> {
    if notes.chars().count() > CLIENT_NOTES_MAX {
        return Err(format!("Keep the notes under {CLIENT_NOTES_MAX} characters."));
    }
    Ok(())
}

/// Work done and not invoiced yet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct UnbilledSummary {
    pub pieces: i64,
    pub minutes: i64,
    /// What the covered time bills at its contract lines' rates (each piece rounded).
    pub amount: Cents,
    /// Time no contract covers: it will not be invoiced until one does.
    pub uncovered_minutes: i64,
}

pub fn summarize_unbilled(rows: &[UnbilledTime]) -> UnbilledSummary {
    let mut s = UnbilledSummary::default();
    for r in rows {
        s.pieces += 1;
        s.minutes += r.minutes;
        s.amount += r.amount;
        if r.line.is_none() {
            s.uncovered_minutes += r.minutes;
        }
    }
    s
}

/// The tickets part of the summary: open (active) tickets, those running late (an SLA clock
/// or the due date passed), and the oldest few.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct TicketsSummary {
    pub open: i64,
    pub overdue: i64,
    /// Oldest first, without those listed in `late`, at most `SUMMARY_TICKETS`.
    pub oldest: Vec<TicketRow>,
    /// Running late, oldest first, at most `SUMMARY_TICKETS`.
    pub late: Vec<TicketRow>,
}

pub const SUMMARY_TICKETS: usize = 5;

/// Late: an SLA clock or the due date has passed.
pub fn is_late(t: &TicketRow) -> bool {
    t.overdue || t.due_overdue
}

/// From all of a client's open tickets, any order.
pub fn summarize_tickets(open: &[TicketRow]) -> TicketsSummary {
    let mut by_age: Vec<&TicketRow> = open.iter().collect();
    by_age.sort_by(|a, b| b.age_min.cmp(&a.age_min).then(a.id.cmp(&b.id)));
    let late: Vec<TicketRow> = by_age.iter().filter(|t| is_late(t)).take(SUMMARY_TICKETS).map(|t| (*t).clone()).collect();
    TicketsSummary {
        open: open.len() as i64,
        overdue: open.iter().filter(|t| is_late(t)).count() as i64,
        oldest: by_age.iter().filter(|t| !late.iter().any(|l| l.id == t.id)).take(SUMMARY_TICKETS).map(|t| (*t).clone()).collect(),
        late,
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ClientSummary {
    pub client: Client,
    pub tickets: TicketsSummary,
    pub owed: Ageing,
    pub unbilled: UnbilledSummary,
    /// Contracts active today.
    pub contracts: Vec<Contract>,
    pub contacts: Vec<Contact>,
    pub locations: Vec<Location>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Chip, Priority, ReplyStatus, Status, StatusKind};

    fn row(id: Id, age_min: i64, overdue: bool, due_overdue: bool) -> TicketRow {
        TicketRow {
            id,
            reference: format!("T-{id}"),
            title: "x".into(),
            client_name: "Acme".into(),
            status: Chip::of_status(Status::New),
            status_kind: StatusKind::Open,
            priority: Chip::of_priority(Priority::Normal),
            assignee_name: None,
            updated_at: 0,
            age_min,
            sla_due_at: None,
            sla_kind: None,
            overdue,
            minutes_logged: 0,
            board_name: String::new(),
            reply: ReplyStatus::WaitingOnUs,
            due_at: None,
            due_overdue,
            tags: vec![],
            charges_total: 0,
            billing: crate::BillingStatus::NonBillable,
            merged_into: None,
            team: None,
        }
    }

    #[test]
    fn ticket_summary_counts_late_and_lists_the_oldest() {
        let open: Vec<TicketRow> = (1..=8).map(|i| row(i, i * 100, i == 2, i == 7)).collect();
        let s = summarize_tickets(&open);
        assert_eq!((s.open, s.overdue), (8, 2), "late: an SLA clock or the due date passed");
        assert_eq!(s.oldest.iter().map(|t| t.id).collect::<Vec<_>>(), vec![8, 6, 5, 4, 3], "one listed as late is not listed again");
        assert_eq!(s.late.iter().map(|t| t.id).collect::<Vec<_>>(), vec![7, 2]);
        assert_eq!(summarize_tickets(&[]), TicketsSummary::default());
    }

    #[test]
    fn unbilled_summary_separates_uncovered_time() {
        let t = |minutes: i64, rate: Option<Cents>| UnbilledTime {
            entry_id: 1,
            ticket_id: 1,
            reference: "T-1".into(),
            title: String::new(),
            on: "2026-12-01".into(),
            work_type_id: None,
            minutes,
            line: rate.map(|r| LineRef { contract_id: 1, line_id: 1, rate: r }),
            amount: rate.map(|r| hourly_amount(minutes, r)).unwrap_or(0),
        };
        let s = summarize_unbilled(&[t(30, Some(12_500)), t(7, Some(12_500)), t(45, None)]);
        assert_eq!(s, UnbilledSummary { pieces: 3, minutes: 82, amount: 6_250 + 1_458, uncovered_minutes: 45 });
    }

    #[test]
    fn locations_and_notes_rules() {
        let l = Location { id: 0, client_id: 1, name: "Head office".into(), address: "1 Main St".into() };
        assert!(validate_location(&l).is_ok());
        assert!(validate_location(&Location { name: " ".into(), ..l.clone() }).unwrap_err().contains("Give the location a name"));
        assert!(validate_location(&Location { address: "a\nb\nc\nd\ne\nf\ng".into(), ..l }).unwrap_err().contains("six"));
        assert!(validate_client_notes(&"x".repeat(CLIENT_NOTES_MAX)).is_ok());
        assert!(validate_client_notes(&"x".repeat(CLIENT_NOTES_MAX + 1)).is_err());
    }
}
