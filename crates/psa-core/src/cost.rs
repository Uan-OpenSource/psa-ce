//! Cost rate per tech and profit (#81). A tech's cost rate is kept by date (the store holds the
//! history, append-only); time has a cost as well as a price. Rules:
//!
//! 1. The rate for a day is the latest rate whose from-date is on or before it; before the first
//!    there is none, and the time is counted as "without a cost rate", never guessed.
//! 2. An entry's cost = its minutes x the hourly rate on the day it started / 60, in integer cents,
//!    half away from zero, per entry.
//! 3. The profit report works over the finalized invoice lines issued in the range (the lines of
//!    Reports > Revenue, before tax): revenue = the line's amount; product cost = the unit cost
//!    kept with the line times its quantity (#33) plus the item cost of non-time charges on it;
//!    labour cost = the cost of the time billed on it; profit = revenue - both costs; margin =
//!    profit / revenue in whole percent, half away from zero ("No revenue" at 0).
//! 4. Every table is a grouping of the same lines (client, contract, service, project) or of the
//!    same time entries (tech), so every total equals its figure and its list.

use crate::reports::{fig, report_period, table, ReportKind, ReportTable, ReportView};
use crate::{fmt_money, Cents, Id, Ts, MONEY_MAX};
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The highest hourly cost rate.
pub const COST_RATE_MAX: Cents = MONEY_MAX;

/// A rate as kept: from this day, this many cents an hour.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CostRate {
    pub id: Id,
    pub tech_id: Id,
    /// "2026-10-01".
    pub from: String,
    pub rate: Cents,
    /// "$45.00".
    pub rate_text: String,
    pub set_by: Option<String>,
    pub set_at: Ts,
}

pub fn validate_cost_rate(rate: Cents, from: &str) -> Result<NaiveDate, String> {
    if !(0..=COST_RATE_MAX).contains(&rate) {
        return Err(format!("Keep the cost rate between $0.00 and {} an hour.", fmt_money(COST_RATE_MAX)));
    }
    crate::parse_date(from).map_err(|e| format!("From: {e}"))
}

/// The hourly rate on `day` ("2026-12-14") from rates sorted by their from-date.
pub fn rate_on(rates: &[(String, Cents)], day: &str) -> Option<Cents> {
    rates.iter().filter(|(from, _)| from.as_str() <= day).max_by(|a, b| a.0.cmp(&b.0)).map(|(_, r)| *r)
}

/// minutes x hourly rate / 60 in cents, half away from zero.
pub fn time_cost(minutes: i64, rate: Cents) -> Cents {
    let n = minutes * rate;
    if n >= 0 {
        (n + 30) / 60
    } else {
        -((-n + 30) / 60)
    }
}

/// Whole percent, half away from zero, or None when there is no revenue.
pub fn profit_margin_percent(profit: Cents, revenue: Cents) -> Option<i64> {
    if revenue <= 0 {
        return None;
    }
    let n = profit * 100;
    Some(if n >= 0 { (2 * n + revenue) / (2 * revenue) } else { -((2 * -n + revenue) / (2 * revenue)) })
}

fn margin_text(profit: Cents, revenue: Cents) -> String {
    profit_margin_percent(profit, revenue).map(|p| format!("{p}%")).unwrap_or_else(|| "No revenue".into())
}

/// One invoice line with what it cost.
#[derive(Debug, Clone, PartialEq)]
pub struct RepProfitLine {
    pub line_id: Id,
    pub invoice: String,
    pub issued_on: String,
    pub client: String,
    /// The contract it bills under, or "No contract".
    pub contract: String,
    /// The service or charge item, or "Other lines".
    pub service: String,
    /// The project of the ticket the time or charge is on, or "No project".
    pub project: String,
    pub revenue: Cents,
    pub product_cost: Cents,
    pub labour_cost: Cents,
    pub labour_minutes: i64,
}

impl RepProfitLine {
    pub fn cost(&self) -> Cents {
        self.product_cost + self.labour_cost
    }
    pub fn profit(&self) -> Cents {
        self.revenue - self.cost()
    }
}

/// Time billed on the report's lines, per tech.
#[derive(Debug, Clone, PartialEq)]
pub struct RepLabour {
    pub tech: String,
    pub minutes: i64,
    pub cost: Cents,
    /// Entries (and their minutes) with no cost rate on their day.
    pub unrated_entries: i64,
    pub unrated_minutes: i64,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct ProfitData {
    pub lines: Vec<RepProfitLine>,
    pub labour: Vec<RepLabour>,
}

fn group(lines: &[RepProfitLine], key: impl Fn(&RepProfitLine) -> String) -> BTreeMap<String, (Cents, Cents, Cents)> {
    let mut m: BTreeMap<String, (Cents, Cents, Cents)> = BTreeMap::new();
    for l in lines {
        let e = m.entry(key(l)).or_default();
        e.0 += l.revenue;
        e.1 += l.product_cost;
        e.2 += l.labour_cost;
    }
    m
}

fn group_table(id: &str, title: &str, first: &str, lines: &[RepProfitLine], key: impl Fn(&RepProfitLine) -> String) -> ReportTable {
    let g = group(lines, key);
    let cols = [(first, false), ("Revenue", true), ("Product cost", true), ("Labour cost", true), ("Profit", true), ("Margin", true)];
    let row = |name: &str, (r, p, l): (Cents, Cents, Cents)| vec![name.to_string(), fmt_money(r), fmt_money(p), fmt_money(l), fmt_money(r - p - l), margin_text(r - p - l, r)];
    let (tr, tp, tl) = g.values().fold((0, 0, 0), |a, v| (a.0 + v.0, a.1 + v.1, a.2 + v.2));
    table(id, title, &cols, g.iter().map(|(k, v)| row(k, *v)).collect(), Some(row("Total", (tr, tp, tl))))
}

pub fn profit_view(d: &ProfitData, from: NaiveDate, to: NaiveDate) -> ReportView {
    let revenue: Cents = d.lines.iter().map(|l| l.revenue).sum();
    let product: Cents = d.lines.iter().map(|l| l.product_cost).sum();
    let labour: Cents = d.lines.iter().map(|l| l.labour_cost).sum();
    let profit = revenue - product - labour;
    let (unrated_e, unrated_m) = d.labour.iter().fold((0, 0), |a, l| (a.0 + l.unrated_entries, a.1 + l.unrated_minutes));
    let (lab_min, lab_cost): (i64, Cents) = d.labour.iter().fold((0, 0), |a, l| (a.0 + l.minutes, a.1 + l.cost));
    let lines = d
        .lines
        .iter()
        .map(|l| vec![l.issued_on.clone(), l.invoice.clone(), l.client.clone(), l.contract.clone(), l.service.clone(), l.project.clone(), fmt_money(l.revenue), fmt_money(l.product_cost), fmt_money(l.labour_cost), fmt_money(l.profit()), margin_text(l.profit(), l.revenue)])
        .collect();
    let labour_rows = d.labour.iter().map(|l| vec![l.tech.clone(), crate::hours_text(l.minutes), fmt_money(l.cost), l.unrated_entries.to_string()]).collect();
    ReportView {
        kind: ReportKind::Profit,
        title: "Profit".into(),
        from: crate::date_text(from),
        to: crate::date_text(to),
        period: report_period(from, to),
        figures: vec![
            fig("revenue", "Revenue", fmt_money(revenue)),
            fig("product_cost", "Product cost", fmt_money(product)),
            fig("labour_cost", "Labour cost", fmt_money(labour)),
            fig("profit", "Profit", fmt_money(profit)),
            fig("margin", "Margin", margin_text(profit, revenue)),
            fig("unrated", "Time without a cost rate", format!("{} entries", unrated_e)),
        ],
        tables: vec![
            group_table("by_client", "By client", "Client", &d.lines, |l| l.client.clone()),
            group_table("by_contract", "By contract", "Contract", &d.lines, |l| l.contract.clone()),
            group_table("by_service", "By service", "Service", &d.lines, |l| l.service.clone()),
            group_table("by_project", "By project", "Project", &d.lines, |l| l.project.clone()),
            table("by_tech", "Labour by tech", &[("Tech", false), ("Time billed", true), ("Cost", true), ("Entries without a rate", true)], labour_rows, Some(vec!["Total".into(), crate::hours_text(lab_min), fmt_money(lab_cost), unrated_e.to_string()])),
            table(
                "lines",
                "Invoice lines",
                &[("Issued", false), ("Invoice", false), ("Client", false), ("Contract", false), ("Service", false), ("Project", false), ("Revenue", true), ("Product cost", true), ("Labour cost", true), ("Profit", true), ("Margin", true)],
                lines,
                Some(vec!["Total".into(), String::new(), String::new(), String::new(), String::new(), String::new(), fmt_money(revenue), fmt_money(product), fmt_money(labour), fmt_money(profit), margin_text(profit, revenue)]),
            ),
        ],
        notes: vec![
            "Finalized invoice lines issued in the range, before tax. Product cost is the unit cost kept with the line (#33) and the item cost of charges that are not time; labour cost is the time billed on the line at each tech's cost rate on the day it started.".into(),
            format!("{unrated_m} minutes of billed time have no cost rate on their day and count as $0.00 cost: set the rate in Settings > Cost rates."),
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> NaiveDate {
        crate::parse_date(s).unwrap()
    }

    #[test]
    fn the_rate_for_a_day_is_the_latest_one_from_on_or_before_it() {
        let r = vec![("2026-01-01".to_string(), 4_000), ("2026-10-01".to_string(), 4_500)];
        assert_eq!(rate_on(&r, "2025-12-31"), None);
        assert_eq!(rate_on(&r, "2026-01-01"), Some(4_000));
        assert_eq!(rate_on(&r, "2026-09-30"), Some(4_000));
        assert_eq!(rate_on(&r, "2026-10-01"), Some(4_500));
        assert_eq!(rate_on(&[], "2026-10-01"), None);
    }

    #[test]
    fn time_cost_is_whole_cents_half_away_from_zero() {
        assert_eq!(time_cost(60, 4_500), 4_500);
        assert_eq!(time_cost(45, 4_500), 3_375);
        assert_eq!(time_cost(1, 4_500), 75);
        assert_eq!(time_cost(1, 4_510), 75, "75.17 cents");
        assert_eq!(time_cost(1, 4_530), 76, "75.5 rounds up");
        assert_eq!(time_cost(0, 4_500), 0);
    }

    #[test]
    fn margin_rounds_half_away_and_says_when_there_is_no_revenue() {
        assert_eq!(profit_margin_percent(500, 1_000), Some(50));
        assert_eq!(profit_margin_percent(1, 3), Some(33));
        assert_eq!(profit_margin_percent(1, 8), Some(13), "12.5 up");
        assert_eq!(profit_margin_percent(-1, 8), Some(-13));
        assert_eq!(profit_margin_percent(-500, 1_000), Some(-50));
        assert_eq!(profit_margin_percent(5, 0), None);
    }

    #[test]
    fn a_rate_is_checked() {
        assert!(validate_cost_rate(4_500, "2026-10-01").is_ok());
        assert!(validate_cost_rate(-1, "2026-10-01").unwrap_err().contains("Keep the cost rate"));
        assert!(validate_cost_rate(4_500, "October").unwrap_err().starts_with("From:"));
    }

    fn line(id: Id, client: &str, contract: &str, service: &str, project: &str, revenue: Cents, product: Cents, labour: Cents) -> RepProfitLine {
        RepProfitLine { line_id: id, invoice: format!("INV-{id}"), issued_on: "2026-12-01".into(), client: client.into(), contract: contract.into(), service: service.into(), project: project.into(), revenue, product_cost: product, labour_cost: labour, labour_minutes: 60 }
    }

    #[test]
    fn every_table_total_equals_the_figure_and_the_list() {
        let data = ProfitData {
            lines: vec![line(1, "Acme", "Care", "Remote support", "No project", 12_500, 0, 4_500), line(2, "Acme", "Care", "Backup", "No project", 3_000, 1_200, 0), line(3, "Bolt", "No contract", "Labor", "Rollout", 20_000, 0, 9_000)],
            labour: vec![RepLabour { tech: "Avery".into(), minutes: 180, cost: 13_500, unrated_entries: 0, unrated_minutes: 0 }],
        };
        let v = profit_view(&data, d("2026-12-01"), d("2026-12-14"));
        let f = |id: &str| v.figures.iter().find(|x| x.id == id).unwrap().value.clone();
        assert_eq!((f("revenue").as_str(), f("product_cost").as_str(), f("labour_cost").as_str(), f("profit").as_str(), f("margin").as_str()), ("$355.00", "$12.00", "$135.00", "$208.00", "59%"));
        for t in ["by_client", "by_contract", "by_service", "by_project", "lines"] {
            let tab = v.tables.iter().find(|x| x.id == t).unwrap();
            let total = tab.total.as_ref().unwrap();
            let col = tab.columns.iter().position(|c| c == "Revenue").unwrap();
            assert_eq!(total[col], "$355.00", "{t}");
        }
        let by_client = v.tables.iter().find(|x| x.id == "by_client").unwrap();
        assert_eq!(by_client.rows[0], vec!["Acme", "$155.00", "$12.00", "$45.00", "$98.00", "63%"]);
        assert_eq!(v.tables.iter().find(|x| x.id == "lines").unwrap().rows.len(), 3);
        assert_eq!(v.tables.iter().find(|x| x.id == "by_tech").unwrap().total.as_ref().unwrap()[2], f("labour_cost"));
    }
}
