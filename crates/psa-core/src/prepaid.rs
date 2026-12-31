//! Prepaid hour blocks (#32): a client buys hours (a charge of a "Prepay hours" item, or a
//! recurring run's top-up), contract labour draws them down, and the balance is the sum of an
//! append-only ledger. Low and growing balances raise an alert; the statement shows hours bought
//! and used per month.
//!
//! Rules, each tested below:
//! - Low: the balance is under 2 hours, or under a fifth of the last purchase.
//! - Growing: in each of the last three months more was bought than used, and the balance is over
//!   twice the hours used in those three months (hours banked and not used are worth a call).
//! - The statement's months run oldest first; each ends with the balance after it.

use crate::{fmt_minutes, Id, Ts};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PrepaidKind {
    /// Sold on a charge (a Prepay hours item).
    Purchase,
    /// Added by a recurring run (#52).
    TopUp,
    /// Contract labour used them.
    Draw,
    /// A drawing charge was removed: the hours came back.
    Return,
    /// A purchase charge was removed before anything was used.
    Cancel,
}

impl PrepaidKind {
    pub fn key(self) -> &'static str {
        match self {
            PrepaidKind::Purchase => "purchase",
            PrepaidKind::TopUp => "top_up",
            PrepaidKind::Draw => "draw",
            PrepaidKind::Return => "return",
            PrepaidKind::Cancel => "cancel",
        }
    }
    pub fn from_key(s: &str) -> Option<PrepaidKind> {
        [PrepaidKind::Purchase, PrepaidKind::TopUp, PrepaidKind::Draw, PrepaidKind::Return, PrepaidKind::Cancel].into_iter().find(|x| x.key() == s)
    }
    /// Bought (as opposed to used).
    pub fn bought(self) -> bool {
        matches!(self, PrepaidKind::Purchase | PrepaidKind::TopUp | PrepaidKind::Cancel)
    }
}

/// One line of a client's prepaid ledger: + minutes in, - minutes out.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PrepaidEntry {
    pub id: Id,
    pub client_id: Id,
    pub at: Ts,
    /// "2026-12-14" (billing time zone), for the statement's months.
    pub on: String,
    pub minutes: i64,
    pub kind: PrepaidKind,
    pub charge_id: Option<Id>,
    pub note: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StatementRow {
    /// "2026-12".
    pub month: String,
    pub bought: i64,
    pub used: i64,
    /// The balance at the month's end.
    pub balance: i64,
}

/// Hours bought and used per month, oldest first, from the ledger (any order).
pub fn prepaid_statement(entries: &[PrepaidEntry]) -> Vec<StatementRow> {
    let mut by: std::collections::BTreeMap<String, (i64, i64)> = Default::default();
    for e in entries {
        let m = e.on.get(..7).unwrap_or("").to_string();
        let row = by.entry(m).or_default();
        if e.kind.bought() {
            row.0 += e.minutes;
        } else {
            row.1 -= e.minutes;
        }
    }
    let mut balance = 0;
    by.into_iter()
        .map(|(month, (bought, used))| {
            balance += bought - used;
            StatementRow { month, bought, used, balance }
        })
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PrepaidAlert {
    Low,
    Growing,
}

/// The alert for a balance, from the statement (oldest first) and the last purchase or top-up.
pub fn prepaid_alert(statement: &[StatementRow], last_bought: i64) -> Option<PrepaidAlert> {
    let balance = statement.last().map(|r| r.balance).unwrap_or(0);
    if statement.is_empty() {
        return None;
    }
    if balance < 120 || (last_bought > 0 && balance * 5 < last_bought) {
        return Some(PrepaidAlert::Low);
    }
    let recent: Vec<&StatementRow> = statement.iter().rev().take(3).collect();
    let used: i64 = recent.iter().map(|r| r.used).sum();
    if recent.len() == 3 && recent.iter().all(|r| r.bought > r.used) && balance > 2 * used {
        return Some(PrepaidAlert::Growing);
    }
    None
}

/// The sentence for an alert.
pub fn prepaid_alert_text(alert: PrepaidAlert, balance: i64) -> String {
    match alert {
        PrepaidAlert::Low => format!("Prepaid hours are running low: {} left.", fmt_minutes(balance.max(0))),
        PrepaidAlert::Growing => format!("Prepaid hours keep growing: {} banked and more bought than used three months running. Worth a talk with the client.", fmt_minutes(balance)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn e(on: &str, minutes: i64, kind: PrepaidKind) -> PrepaidEntry {
        PrepaidEntry { id: 0, client_id: 1, at: 0, on: on.into(), minutes, kind, charge_id: None, note: String::new() }
    }

    #[test]
    fn the_statement_sums_months_and_carries_the_balance() {
        let s = prepaid_statement(&[
            e("2026-10-02", 600, PrepaidKind::Purchase),
            e("2026-10-20", -90, PrepaidKind::Draw),
            e("2026-11-03", -120, PrepaidKind::Draw),
            e("2026-11-05", 30, PrepaidKind::Return),
            e("2026-12-01", 600, PrepaidKind::TopUp),
        ]);
        let flat: Vec<(&str, i64, i64, i64)> = s.iter().map(|r| (r.month.as_str(), r.bought, r.used, r.balance)).collect();
        assert_eq!(flat, vec![("2026-10", 600, 90, 510), ("2026-11", 0, 90, 420), ("2026-12", 600, 0, 1020)]);
    }

    #[test]
    fn low_and_growing_balances_raise_an_alert() {
        let row = |m: &str, bought, used, balance| StatementRow { month: m.into(), bought, used, balance };
        assert_eq!(prepaid_alert(&[], 0), None);
        assert_eq!(prepaid_alert(&[row("2026-12", 600, 500, 100)], 600), Some(PrepaidAlert::Low), "under 2 hours");
        assert_eq!(prepaid_alert(&[row("2026-12", 6000, 4900, 1100)], 6000), Some(PrepaidAlert::Low), "under a fifth of the last purchase");
        assert_eq!(prepaid_alert(&[row("2026-12", 600, 300, 300)], 600), None);
        let growing = [row("2026-10", 600, 60, 540), row("2026-11", 600, 30, 1110), row("2026-12", 600, 0, 1710)];
        assert_eq!(prepaid_alert(&growing, 600), Some(PrepaidAlert::Growing));
        let used = [row("2026-10", 600, 500, 100 + 400), row("2026-11", 600, 590, 510), row("2026-12", 600, 580, 530)];
        assert_eq!(prepaid_alert(&used, 600), None, "bought a little more than used, but a balance in step with use");
        assert!(prepaid_alert_text(PrepaidAlert::Low, 90).contains("1h 30m left"));
    }
}
