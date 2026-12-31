//! Money at a glance (#58): the invoice list's four figures and the client page's money header.
//! Each figure opens the list it counts; the store's tests check they agree.
//!
//! - Drafts: invoices not finalized yet; the amount is their totals.
//! - Open: finalized invoices still owing something; the amount is what they owe.
//! - Overdue: the open ones past their due date (due today is not overdue).
//! - Paid, last 30 days: finalized invoices that owe nothing and whose last payment was received
//!   in the last 30 days (billing time zone); the amount is their totals.

use crate::{Cents, InvoiceState, InvoiceSummary};
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

pub const PAID_WINDOW_DAYS: i64 = 30;

/// The first day of the paid window that ends on `today`.
pub fn paid_window_start(today: NaiveDate) -> NaiveDate {
    today - chrono::Duration::days(PAID_WINDOW_DAYS - 1)
}

/// A set of invoices a figure opens.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InvoiceSet {
    Draft,
    Open,
    Overdue,
    Paid30,
}

impl InvoiceSet {
    pub const ALL: [InvoiceSet; 4] = [InvoiceSet::Draft, InvoiceSet::Open, InvoiceSet::Overdue, InvoiceSet::Paid30];
    pub fn label(self) -> &'static str {
        match self {
            InvoiceSet::Draft => "Drafts",
            InvoiceSet::Open => "Open",
            InvoiceSet::Overdue => "Overdue",
            InvoiceSet::Paid30 => "Paid, last 30 days",
        }
    }

    /// Whether `i` belongs to the set on `today`; `last_paid` is the newest payment date.
    pub fn holds(self, i: &InvoiceSummary, last_paid: Option<NaiveDate>, today: NaiveDate) -> bool {
        let fin = i.state == InvoiceState::Finalized;
        match self {
            InvoiceSet::Draft => i.state == InvoiceState::Draft,
            InvoiceSet::Open => fin && i.owed() > 0,
            InvoiceSet::Overdue => fin && i.owed() > 0 && i.due_on.as_deref().and_then(|d| crate::parse_date(d).ok()).is_some_and(|d| d < today),
            InvoiceSet::Paid30 => fin && i.owed() == 0 && last_paid.is_some_and(|p| (today - p).num_days() < PAID_WINDOW_DAYS && p <= today),
        }
    }

    /// What the set's figure adds up for one invoice.
    pub fn amount(self, i: &InvoiceSummary) -> Cents {
        match self {
            InvoiceSet::Draft | InvoiceSet::Paid30 => i.total,
            InvoiceSet::Open | InvoiceSet::Overdue => i.owed(),
        }
    }
}

/// One figure: how many and how much.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CountAmount {
    pub count: i64,
    pub amount: Cents,
}

/// The invoice list's header.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct InvoiceGlance {
    pub draft: CountAmount,
    pub open: CountAmount,
    pub overdue: CountAmount,
    pub paid_30: CountAmount,
}

/// The client page's money header.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ClientGlance {
    /// What its finalized invoices still owe.
    pub balance: Cents,
    /// Prepaid minutes left (#32); None when the client has never had prepaid hours.
    pub prepaid_minutes: Option<i64>,
    /// Credit on account (#34).
    pub credit: Cents,
    /// Every finalized invoice's total, all time.
    pub invoiced: Cents,
    pub invoices: i64,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inv(state: InvoiceState, due: &str, total: Cents, paid: Cents) -> InvoiceSummary {
        InvoiceSummary {
            id: 1,
            client_id: 1,
            client: "Acme".into(),
            number: None,
            state,
            period_start: String::new(),
            period_end: String::new(),
            issued_on: None,
            due_on: Some(due.into()),
            total,
            paid,
            credited: 0,
        }
    }

    #[test]
    fn each_invoice_lands_in_the_sets_the_rules_say() {
        let d = |s: &str| crate::parse_date(s).unwrap();
        let today = d("2026-12-14");
        let f = InvoiceState::Finalized;
        let late = inv(f, "2026-12-13", 10_000, 4_000);
        assert!(InvoiceSet::Open.holds(&late, None, today) && InvoiceSet::Overdue.holds(&late, None, today));
        assert_eq!(InvoiceSet::Overdue.amount(&late), 6_000);
        let due_today = inv(f, "2026-12-14", 10_000, 0);
        assert!(InvoiceSet::Open.holds(&due_today, None, today) && !InvoiceSet::Overdue.holds(&due_today, None, today));
        let paid = inv(f, "2026-11-01", 10_000, 10_000);
        assert!(InvoiceSet::Paid30.holds(&paid, Some(d("2026-11-15")), today), "29 days ago");
        assert!(!InvoiceSet::Paid30.holds(&paid, Some(d("2026-11-14")), today), "30 days ago is outside");
        assert!(!InvoiceSet::Paid30.holds(&paid, None, today), "settled by credit only");
        assert_eq!(InvoiceSet::Paid30.amount(&paid), 10_000);
        let draft = inv(InvoiceState::Draft, "", 5_000, 0);
        assert!(InvoiceSet::Draft.holds(&draft, None, today) && !InvoiceSet::Open.holds(&draft, None, today));
    }
}
