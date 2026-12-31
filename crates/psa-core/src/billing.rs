//! Billing rules: money, the service catalog. Money is always integer cents (`Cents`), never
//! a float; USD only for now (#2), with the currency code stored beside every amount so
//! other currencies can be added without changing stored data.

use crate::{Id, Ts};
/// Calendar dates (billing days, periods, due dates), re-exported for the store and shells.
pub use chrono::{Datelike, Duration as DateSpan, NaiveDate};
use serde::{Deserialize, Serialize};

/// An amount of money in cents.
pub type Cents = i64;

/// The one currency of Phase 1 (#2). Stored on contracts, invoices and payments, not shown.
pub const CURRENCY: &str = "USD";

/// The largest price or amount a person may type: $10,000,000.00.
pub const MONEY_MAX: Cents = 1_000_000_000;

/// `n / d` rounded to the nearest whole number, halves away from zero (2.5 -> 3, -2.5 -> -3).
/// The one rounding rule for money: hourly amounts, tax, months of a fee.
pub fn round_div(n: i128, d: i128) -> i64 {
    assert!(d > 0, "round_div needs a positive divisor");
    let q = n / d;
    let r = n % d;
    let q = if 2 * r.abs() >= d { q + n.signum() } else { q };
    q as i64
}

/// "$1,234.56", "-$5.00".
pub fn fmt_money(c: Cents) -> String {
    let neg = c < 0;
    let a = c.unsigned_abs();
    let whole = (a / 100).to_string();
    let mut grouped = String::new();
    for (i, ch) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i) % 3 == 0 {
            grouped.push(',');
        }
        grouped.push(ch);
    }
    format!("{}${grouped}.{:02}", if neg { "-" } else { "" }, a % 100)
}

/// The amount as an input box shows it: "1234.56".
pub fn money_input(c: Cents) -> String {
    format!("{}{}.{:02}", if c < 0 { "-" } else { "" }, c.unsigned_abs() / 100, c.unsigned_abs() % 100)
}

/// Reads an amount a person typed: "1,234.56", "$12", "12.5", " 0.99 ". No negatives, at
/// most two decimals (a price with fractions of a cent is refused, not rounded).
pub fn parse_money(text: &str) -> Result<Cents, String> {
    let t = text.trim().trim_start_matches('$').trim().replace(',', "");
    if t.is_empty() {
        return Err("Enter an amount, such as 125.00.".into());
    }
    if t.starts_with('-') {
        return Err("Enter an amount of zero or more.".into());
    }
    let (whole, frac) = match t.split_once('.') {
        Some((w, f)) => (w, f),
        None => (t.as_str(), ""),
    };
    let digits = |s: &str| s.chars().all(|c| c.is_ascii_digit());
    if !digits(whole) || !digits(frac) || (whole.is_empty() && frac.is_empty()) {
        return Err(format!("{} is not an amount. Write it as 125.00.", text.trim()));
    }
    if frac.len() > 2 {
        return Err("Use at most two decimals (whole cents).".into());
    }
    if whole.len() > 12 {
        return Err(format!("Keep amounts under {}.", fmt_money(MONEY_MAX)));
    }
    let w: i64 = if whole.is_empty() { 0 } else { whole.parse().map_err(|_| "That amount is too large.".to_string())? };
    let f: i64 = format!("{frac:0<2}").parse().unwrap_or(0);
    let c = w * 100 + f;
    if c > MONEY_MAX {
        return Err(format!("Keep amounts under {}.", fmt_money(MONEY_MAX)));
    }
    Ok(c)
}

// ---------------------------------------------------------------- service catalog

/// What a service is, for grouping and reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum ServiceKind {
    ManagedServices,
    HourlySupport,
    Backup,
    Security,
    Licences,
    Project,
    Other,
}

impl ServiceKind {
    pub const ALL: [ServiceKind; 7] = [
        ServiceKind::ManagedServices,
        ServiceKind::HourlySupport,
        ServiceKind::Backup,
        ServiceKind::Security,
        ServiceKind::Licences,
        ServiceKind::Project,
        ServiceKind::Other,
    ];
    pub fn label(self) -> &'static str {
        match self {
            ServiceKind::ManagedServices => "Managed services",
            ServiceKind::HourlySupport => "Hourly support",
            ServiceKind::Backup => "Backup",
            ServiceKind::Security => "Security",
            ServiceKind::Licences => "Licences",
            ServiceKind::Project => "Project",
            ServiceKind::Other => "Other",
        }
    }
    pub fn key(self) -> &'static str {
        match self {
            ServiceKind::ManagedServices => "managed_services",
            ServiceKind::HourlySupport => "hourly_support",
            ServiceKind::Backup => "backup",
            ServiceKind::Security => "security",
            ServiceKind::Licences => "licences",
            ServiceKind::Project => "project",
            ServiceKind::Other => "other",
        }
    }
    pub fn from_key(s: &str) -> Option<ServiceKind> {
        ServiceKind::ALL.into_iter().find(|x| x.key() == s)
    }
}

/// How a service is charged: a fixed fee each month, by the hour, or per unit (seats, GB).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum BillingMethod {
    Fixed,
    Hourly,
    PerUnit,
    /// Per node, counted from the client's assets by node type (#67).
    PerNode,
}

impl BillingMethod {
    pub const ALL: [BillingMethod; 4] = [BillingMethod::Fixed, BillingMethod::Hourly, BillingMethod::PerUnit, BillingMethod::PerNode];
    pub fn label(self) -> &'static str {
        match self {
            BillingMethod::Fixed => "Fixed monthly fee",
            BillingMethod::Hourly => "Hourly",
            BillingMethod::PerUnit => "Per unit",
            BillingMethod::PerNode => "Per node, counted from assets",
        }
    }
    /// What the rate is per: "month", "hour", "unit".
    pub fn per(self) -> &'static str {
        match self {
            BillingMethod::Fixed => "month",
            BillingMethod::Hourly => "hour",
            BillingMethod::PerUnit => "unit",
            BillingMethod::PerNode => "node",
        }
    }
    pub fn key(self) -> &'static str {
        match self {
            BillingMethod::Fixed => "fixed",
            BillingMethod::Hourly => "hourly",
            BillingMethod::PerUnit => "per_unit",
            BillingMethod::PerNode => "per_node",
        }
    }
    pub fn from_key(s: &str) -> Option<BillingMethod> {
        BillingMethod::ALL.into_iter().find(|x| x.key() == s)
    }
}

/// A service the MSP sells, with its default rate (per month, hour or unit by method).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Service {
    pub id: Id,
    pub name: String,
    pub kind: ServiceKind,
    pub method: BillingMethod,
    /// Default rate in cents, per `method.per()`.
    pub rate: Cents,
    /// Charged tax in the client's tax region (#17).
    pub taxable: bool,
    pub retired: bool,
}

pub fn validate_service(s: &Service) -> Result<(), String> {
    crate::validate_name("service", &s.name)?;
    if !(0..=MONEY_MAX).contains(&s.rate) {
        return Err(format!("Keep the rate between $0.00 and {}.", fmt_money(MONEY_MAX)));
    }
    Ok(())
}

/// "$125.00 / hour".
pub fn fmt_rate(rate: Cents, method: BillingMethod) -> String {
    format!("{} / {}", fmt_money(rate), method.per())
}

// ---------------------------------------------------------------- dates

/// A date as stored and typed: "2026-12-14".
pub fn parse_date(text: &str) -> Result<NaiveDate, String> {
    NaiveDate::parse_from_str(text.trim(), "%Y-%m-%d").map_err(|_| format!("{} is not a date. Write it as 2026-12-14.", if text.trim().is_empty() { "An empty box" } else { text.trim() }))
}

pub fn date_text(d: NaiveDate) -> String {
    format!("{:04}-{:02}-{:02}", d.year(), d.month(), d.day())
}

const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];

/// "December" for 12.
pub fn month_name(month: u32) -> &'static str {
    MONTHS[(month.clamp(1, 12) - 1) as usize]
}

/// The calendar date of a moment in a time zone (UTC when the zone is unknown).
pub fn date_in_zone(tz: &str, ts: Ts) -> NaiveDate {
    let utc = chrono::DateTime::from_timestamp(ts, 0).unwrap_or_default();
    match tz.parse::<chrono_tz::Tz>() {
        Ok(z) => utc.with_timezone(&z).date_naive(),
        Err(_) => utc.date_naive(),
    }
}

/// "Dec 4, 2026".
pub fn fmt_date_short(d: NaiveDate) -> String {
    format!("{} {}, {}", &MONTHS[d.month0() as usize][..3], d.day(), d.year())
}

/// "December 4, 2026" for printed documents.
pub fn fmt_date_long(d: NaiveDate) -> String {
    format!("{} {}, {}", MONTHS[d.month0() as usize], d.day(), d.year())
}

/// The number of days in a month.
pub fn days_in_month(year: i32, month: u32) -> u32 {
    let (ny, nm) = if month == 12 { (year + 1, 1) } else { (year, month + 1) };
    NaiveDate::from_ymd_opt(ny, nm, 1).and_then(|d| d.pred_opt()).map(|d| d.day()).unwrap_or(28)
}

/// A day of a month, clamped to the month's length: day 31 of February is the 28th (29th
/// in a leap year).
pub fn clamped_date(year: i32, month: u32, day: u32) -> NaiveDate {
    let day = day.clamp(1, days_in_month(year, month));
    NaiveDate::from_ymd_opt(year, month, day).unwrap_or_default()
}

/// `months` whole months after (or before) a date, keeping the day where the month has it
/// and the month's last day where it does not ("2026-01-31" + 1 month = "2026-02-28").
pub fn add_months(d: NaiveDate, months: i32) -> NaiveDate {
    add_months_on_day(d, months, d.day())
}

/// Like `add_months`, but on a given day of the month (clamped), so a series of billing
/// dates on the 31st comes back to the 31st after February.
pub fn add_months_on_day(d: NaiveDate, months: i32, day: u32) -> NaiveDate {
    let m0 = d.year() * 12 + d.month0() as i32 + months;
    clamped_date(m0.div_euclid(12), m0.rem_euclid(12) as u32 + 1, day)
}

/// A whole count a person typed (a quantity): 1 to `max`.
pub fn parse_count(text: &str, what: &str, max: i64) -> Result<i64, String> {
    match text.trim().replace(',', "").parse::<i64>() {
        Ok(n) if (1..=max).contains(&n) => Ok(n),
        _ => Err(format!("Enter the {what} as a whole number from 1 to {max}.")),
    }
}

// ---------------------------------------------------------------- contracts

/// How a contract line is charged: a fixed fee each month (times a quantity), or the
/// billable time logged on the client's tickets at an hourly rate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LineKind {
    Fixed,
    Hourly,
    /// Per-unit services (#31): the rate per unit per month times that month's count.
    Usage,
    /// Per-node services (#67): one line per node type, counted from assets, at the rate card.
    Nodes,
}

impl LineKind {
    /// Hourly services make hourly lines, fixed services a monthly fee times a quantity, and
    /// per-unit services usage lines billed on each month's count (#31).
    pub fn for_method(m: BillingMethod) -> LineKind {
        match m {
            BillingMethod::Hourly => LineKind::Hourly,
            BillingMethod::Fixed => LineKind::Fixed,
            BillingMethod::PerUnit => LineKind::Usage,
            BillingMethod::PerNode => LineKind::Nodes,
        }
    }
    pub fn key(self) -> &'static str {
        match self {
            LineKind::Fixed => "fixed",
            LineKind::Hourly => "hourly",
            LineKind::Usage => "usage",
            LineKind::Nodes => "nodes",
        }
    }
    pub fn from_key(s: &str) -> Option<LineKind> {
        [LineKind::Fixed, LineKind::Hourly, LineKind::Usage, LineKind::Nodes].into_iter().find(|x| x.key() == s)
    }
    pub fn label(self) -> &'static str {
        match self {
            LineKind::Fixed => "Monthly fee",
            LineKind::Hourly => "Hourly",
            LineKind::Usage => "Per unit, counted monthly",
            LineKind::Nodes => "Per node, counted from assets",
        }
    }
}

pub const QUANTITY_MAX: i64 = 100_000;
pub const DESCRIPTION_MAX: usize = 200;

/// One line of a contract (or a template). `rate` is per month for fixed lines, per hour
/// for hourly ones.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ContractLine {
    /// 0 for a line not saved yet.
    pub id: Id,
    pub service_id: Id,
    pub kind: LineKind,
    pub description: String,
    pub rate: Cents,
    /// Fixed lines: how many (12 workstations). Hourly lines: 1.
    pub quantity: i64,
    /// Hourly lines: the work type it bills; None bills every work type no other line takes.
    pub work_type_id: Option<Id>,
    /// Managed nodes lines (#67): the rate per node type; `rate` is the default rate (0: types
    /// with no rate are not billed). Empty on every other line.
    #[serde(default)]
    pub nodes: crate::NodeCard,
}

impl ContractLine {
    /// The fixed fee for one month (rate times quantity); 0 for hourly lines; for usage lines
    /// the latest count at the rate (an estimate: each month bills its own count).
    pub fn monthly(&self) -> Cents {
        match self.kind {
            LineKind::Fixed | LineKind::Usage => self.rate * self.quantity,
            // Counted from assets at each billing (#67): not known ahead.
            LineKind::Hourly | LineKind::Nodes => 0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Contract {
    pub id: Id,
    pub client_id: Id,
    pub name: String,
    /// First day it bills, "2026-09-01".
    pub start_on: String,
    /// Last day it bills, inclusive; None runs until ended.
    pub end_on: Option<String>,
    /// Always "USD" for now (#2); not shown.
    pub currency: String,
    pub lines: Vec<ContractLine>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ContractState {
    Upcoming,
    Active,
    Ended,
}

impl ContractState {
    pub fn label(self) -> &'static str {
        match self {
            ContractState::Upcoming => "Upcoming",
            ContractState::Active => "Active",
            ContractState::Ended => "Ended",
        }
    }
}

impl Contract {
    fn start(&self) -> Option<NaiveDate> {
        parse_date(&self.start_on).ok()
    }
    fn end(&self) -> Option<NaiveDate> {
        self.end_on.as_deref().and_then(|e| parse_date(e).ok())
    }
    /// Bills on this day: on or after the start, and on or before the end if it has one.
    pub fn active_on(&self, d: NaiveDate) -> bool {
        self.start().is_some_and(|s| s <= d) && self.end().is_none_or(|e| d <= e)
    }
    pub fn state(&self, today: NaiveDate) -> ContractState {
        match (self.start(), self.end()) {
            (Some(s), _) if today < s => ContractState::Upcoming,
            (_, Some(e)) if today > e => ContractState::Ended,
            _ => ContractState::Active,
        }
    }
    /// The fixed fees of one month, all lines together.
    pub fn monthly(&self) -> Cents {
        self.lines.iter().map(ContractLine::monthly).sum()
    }
}

/// A line's own rules, for contracts and templates alike. `services` is the catalog; a new
/// line (id 0) cannot use a retired service, a saved one keeps it.
pub fn validate_line(l: &ContractLine, services: &[Service], n: usize) -> Result<(), String> {
    let s = services.iter().find(|s| s.id == l.service_id).ok_or(format!("Line {n}: choose a service."))?;
    if l.id == 0 && s.retired {
        return Err(format!("Line {n}: {} is retired. Choose another service.", s.name));
    }
    if l.kind != LineKind::for_method(s.method) {
        return Err(format!("Line {n}: {} is charged {}, not as this line.", s.name, s.method.label().to_lowercase()));
    }
    if !(0..=MONEY_MAX).contains(&l.rate) {
        return Err(format!("Line {n}: keep the rate between $0.00 and {}.", fmt_money(MONEY_MAX)));
    }
    if l.description.chars().count() > DESCRIPTION_MAX {
        return Err(format!("Line {n}: keep the description under {DESCRIPTION_MAX} characters."));
    }
    match l.kind {
        LineKind::Fixed if !(1..=QUANTITY_MAX).contains(&l.quantity) => Err(format!("Line {n}: the quantity is 1 to {QUANTITY_MAX}.")),
        LineKind::Fixed if l.work_type_id.is_some() => Err(format!("Line {n}: only hourly lines have a work type.")),
        // A new usage line starts with at least one unit; a saved one shows its latest count, which may be 0.
        LineKind::Usage if !((if l.id == 0 { 1 } else { 0 })..=QUANTITY_MAX).contains(&l.quantity) => Err(format!("Line {n}: the starting count is 1 to {QUANTITY_MAX}.")),
        LineKind::Usage if l.work_type_id.is_some() => Err(format!("Line {n}: only hourly lines have a work type.")),
        LineKind::Hourly if l.quantity != 1 => Err(format!("Line {n}: hourly lines bill the time logged, not a quantity.")),
        LineKind::Nodes if l.work_type_id.is_some() => Err(format!("Line {n}: only hourly lines have a work type.")),
        k if k != LineKind::Nodes && l.nodes != crate::NodeCard::default() => Err(format!("Line {n}: only a Managed nodes line has rates per node type.")),
        _ => Ok(()),
    }
}

/// Hourly lines must not compete for the same time: one line per work type, and one
/// line for "any other work type".
pub fn validate_hourly_lines(lines: &[ContractLine], work_type_name: &dyn Fn(Option<Id>) -> String) -> Result<(), String> {
    let hourly: Vec<Option<Id>> = lines.iter().filter(|l| l.kind == LineKind::Hourly).map(|l| l.work_type_id).collect();
    for (i, w) in hourly.iter().enumerate() {
        if hourly[..i].contains(w) {
            return Err(format!("Two hourly lines bill {}. Keep one.", work_type_name(*w)));
        }
    }
    Ok(())
}

/// The contract's own fields (client, name, dates, currency), checked before its lines.
pub fn validate_contract_head(c: &Contract) -> Result<(), String> {
    if c.client_id <= 0 {
        return Err("Choose the client this contract is for.".into());
    }
    crate::validate_name("contract", &c.name)?;
    let start = parse_date(&c.start_on).map_err(|e| format!("Start date: {e}"))?;
    if let Some(end) = &c.end_on {
        let end = parse_date(end).map_err(|e| format!("End date: {e}"))?;
        if end < start {
            return Err("The end date is before the start date.".into());
        }
    }
    if c.currency != CURRENCY {
        return Err(format!("Contracts are in {CURRENCY} for now."));
    }
    Ok(())
}

pub fn validate_contract(c: &Contract, services: &[Service], work_type_name: &dyn Fn(Option<Id>) -> String) -> Result<(), String> {
    validate_contract_head(c)?;
    for (i, l) in c.lines.iter().enumerate() {
        validate_line(l, services, i + 1)?;
    }
    validate_node_lines(&c.lines)?;
    validate_hourly_lines(&c.lines, work_type_name)
}

/// One Managed nodes line per contract or template: it holds every node type's rate (#67).
pub fn validate_node_lines(lines: &[ContractLine]) -> Result<(), String> {
    if lines.iter().filter(|l| l.kind == LineKind::Nodes).count() > 1 {
        return Err("Keep one per-node line: it holds a rate for every node type.".into());
    }
    Ok(())
}

/// Where a piece of hourly work bills: a contract and line, and the line's rate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct LineRef {
    pub contract_id: Id,
    pub line_id: Id,
    pub rate: Cents,
}

/// The contract line that billable time of a work type, done on a day, bills against.
/// Among the client's contracts active that day (oldest start first): the hourly line for
/// that exact work type, else the line for "any other work type". None: not covered.
pub fn hourly_line_for(contracts: &[Contract], work_type: Option<Id>, on: NaiveDate) -> Option<LineRef> {
    let mut active: Vec<&Contract> = contracts.iter().filter(|c| c.active_on(on)).collect();
    active.sort_by(|a, b| a.start_on.cmp(&b.start_on).then(a.id.cmp(&b.id)));
    let find = |want: Option<Id>| {
        active.iter().find_map(|c| {
            c.lines
                .iter()
                .find(|l| l.kind == LineKind::Hourly && l.work_type_id == want)
                .map(|l| LineRef { contract_id: c.id, line_id: l.id, rate: l.rate })
        })
    };
    work_type.and_then(|w| find(Some(w))).or_else(|| find(None))
}

// ---------------------------------------------------------------- contract templates

/// A standard plan: named lines a new contract starts from (#15). Contracts copy the lines,
/// so changing a template never changes a contract.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ContractTemplate {
    pub id: Id,
    pub name: String,
    pub lines: Vec<ContractLine>,
    pub retired: bool,
}

pub fn validate_template(t: &ContractTemplate, services: &[Service], work_type_name: &dyn Fn(Option<Id>) -> String) -> Result<(), String> {
    crate::validate_name("template", &t.name)?;
    for (i, l) in t.lines.iter().enumerate() {
        validate_line(l, services, i + 1)?;
    }
    validate_node_lines(&t.lines)?;
    validate_hourly_lines(&t.lines, work_type_name)
}

/// A template's lines as new contract lines (not saved yet).
pub fn lines_from_template(t: &ContractTemplate) -> Vec<ContractLine> {
    t.lines.iter().map(|l| ContractLine { id: 0, ..l.clone() }).collect()
}

// ---------------------------------------------------------------- billing cycles (#16)

/// How often a client is invoiced.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Frequency {
    Monthly,
    Quarterly,
    Annually,
}

impl Frequency {
    pub const ALL: [Frequency; 3] = [Frequency::Monthly, Frequency::Quarterly, Frequency::Annually];
    pub fn months(self) -> i32 {
        match self {
            Frequency::Monthly => 1,
            Frequency::Quarterly => 3,
            Frequency::Annually => 12,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Frequency::Monthly => "Monthly",
            Frequency::Quarterly => "Quarterly",
            Frequency::Annually => "Yearly",
        }
    }
    pub fn key(self) -> &'static str {
        match self {
            Frequency::Monthly => "monthly",
            Frequency::Quarterly => "quarterly",
            Frequency::Annually => "annually",
        }
    }
    pub fn from_key(s: &str) -> Option<Frequency> {
        Frequency::ALL.into_iter().find(|x| x.key() == s)
    }
}

/// A client's invoicing schedule: periods of 1, 3 or 12 months starting on `day` of the
/// month (31 means the month's last day where it is shorter), in the months that line up with
/// `anchor_month` (quarterly with anchor 1: January, April, July, October).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct BillingSchedule {
    pub frequency: Frequency,
    pub day: u32,
    pub anchor_month: u32,
}

impl Default for BillingSchedule {
    fn default() -> Self {
        BillingSchedule { frequency: Frequency::Monthly, day: 1, anchor_month: 1 }
    }
}

pub fn validate_schedule(s: &BillingSchedule) -> Result<(), String> {
    if !(1..=31).contains(&s.day) {
        return Err("Choose a billing day from 1 to 31 (31 means the last day of shorter months).".into());
    }
    if !(1..=12).contains(&s.anchor_month) {
        return Err("Choose the month the cycle starts in.".into());
    }
    Ok(())
}

/// One billing period: from `start` up to, not including, `end`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Period {
    pub start: NaiveDate,
    pub end: NaiveDate,
}

impl Period {
    /// The last day inside the period.
    pub fn last_day(&self) -> NaiveDate {
        self.end.pred_opt().unwrap_or(self.end)
    }
    pub fn contains(&self, d: NaiveDate) -> bool {
        self.start <= d && d < self.end
    }
}

/// "Dec 1 – Dec 31, 2026", or "Dec 15, 2026 – Jan 14, 2027" across a year end.
pub fn fmt_period(p: &Period) -> String {
    let last = p.last_day();
    let short = |d: NaiveDate| format!("{} {}", &MONTHS[d.month0() as usize][..3], d.day());
    if p.start.year() == last.year() {
        format!("{} \u{2013} {}, {}", short(p.start), short(last), last.year())
    } else {
        format!("{} \u{2013} {}", fmt_date_short(p.start), fmt_date_short(last))
    }
}

fn month_index(d: NaiveDate) -> i32 {
    d.year() * 12 + d.month0() as i32
}

fn start_in_month(index: i32, day: u32) -> NaiveDate {
    clamped_date(index.div_euclid(12), index.rem_euclid(12) as u32 + 1, day)
}

/// The billing period a day falls in.
pub fn period_containing(s: &BillingSchedule, d: NaiveDate) -> Period {
    let step = s.frequency.months();
    let anchor = s.anchor_month.clamp(1, 12) as i32 - 1;
    let mi = month_index(d);
    // The latest month at or before d's month that lines up with the anchor.
    let mut c = mi - (mi - anchor).rem_euclid(step);
    if start_in_month(c, s.day) > d {
        c -= step;
    }
    Period { start: start_in_month(c, s.day), end: start_in_month(c + step, s.day) }
}

pub fn next_period(s: &BillingSchedule, p: &Period) -> Period {
    period_containing(s, p.end)
}

pub fn previous_period(s: &BillingSchedule, p: &Period) -> Period {
    period_containing(s, p.start.pred_opt().unwrap_or(p.start))
}

/// The first day of each month-long slice of a period (one for monthly, three for quarterly...).
pub fn month_starts(s: &BillingSchedule, p: &Period) -> Vec<NaiveDate> {
    let first = month_index(p.start);
    (0..s.frequency.months()).map(|k| start_in_month(first + k, s.day)).filter(|d| *d < p.end).collect()
}

/// How many months of a contract's fixed fees a period charges: one for each month slice of
/// the period whose first day the contract is active on. No part-month charges: a contract
/// starting mid-month is charged from the next slice, and one ending mid-month is charged for
/// the slice its end falls in only if it was active on that slice's first day.
pub fn months_charged(c: &Contract, s: &BillingSchedule, p: &Period) -> i64 {
    month_starts(s, p).into_iter().filter(|d| c.active_on(*d)).count() as i64
}

// ---------------------------------------------------------------- tax (#17)

/// Tax rates are parts per million: 12.5% is 125_000, 8.875% is 88_750.
pub const RATE_SCALE: i64 = 1_000_000;

/// A tax region (Trinidad and Tobago VAT, a US state or city sales tax) with one rate.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TaxRegion {
    pub id: Id,
    pub name: String,
    /// Parts per million (`RATE_SCALE`).
    pub rate_ppm: i64,
    pub retired: bool,
}

/// Reads a percentage: "12.5", "12.5%", "8.875", "0". Up to four decimals, 0 to 100.
pub fn parse_percent(text: &str) -> Result<i64, String> {
    let t = text.trim().trim_end_matches('%').trim();
    let (whole, frac) = t.split_once('.').unwrap_or((t, ""));
    let digits = |s: &str| s.chars().all(|c| c.is_ascii_digit());
    if t.is_empty() || !digits(whole) || !digits(frac) || whole.len() > 3 {
        return Err(format!("{} is not a percentage. Write it as 12.5.", if t.is_empty() { "An empty box" } else { t }));
    }
    if frac.len() > 4 {
        return Err("Use at most four decimals in a tax rate.".into());
    }
    let w: i64 = if whole.is_empty() { 0 } else { whole.parse().unwrap_or(0) };
    let f: i64 = format!("{frac:0<4}").parse().unwrap_or(0);
    let ppm = w * 10_000 + f;
    if ppm > 100 * 10_000 {
        return Err("A tax rate is 100% or less.".into());
    }
    Ok(ppm)
}

/// "12.5%", "8.875%", "0%".
pub fn fmt_percent(ppm: i64) -> String {
    let whole = ppm / 10_000;
    let frac = format!("{:04}", ppm % 10_000);
    let frac = frac.trim_end_matches('0');
    if frac.is_empty() { format!("{whole}%") } else { format!("{whole}.{frac}%") }
}

pub fn validate_tax_region(t: &TaxRegion) -> Result<(), String> {
    crate::validate_name("tax region", &t.name)?;
    if !(0..=RATE_SCALE).contains(&t.rate_ppm) {
        return Err("A tax rate is between 0% and 100%.".into());
    }
    Ok(())
}

/// The tax on one invoice line: the line's amount times the rate, rounded to the cent half
/// away from zero. Tax is worked out per line and the invoice's tax is the sum of its lines'
/// (it can differ by a cent from the rate applied to the subtotal; the lines are what is
/// printed). A line not taxable, or a client with no region, pays none.
pub fn line_tax(amount: Cents, taxable: bool, rate_ppm: Option<i64>) -> Cents {
    match (taxable, rate_ppm) {
        (true, Some(r)) => round_div(amount as i128 * r as i128, RATE_SCALE as i128),
        _ => 0,
    }
}

// ---------------------------------------------------------------- our company (#18)

/// The MSP's own details, printed on invoices.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Company {
    pub name: String,
    /// Several lines.
    pub address: String,
    pub phone: String,
    pub email: String,
    /// "EIN 12-3456789", "VAT reg. 123456".
    pub tax_number: String,
    /// How to pay, printed under the totals.
    pub payment_instructions: String,
    /// Days from the invoice date to the due date: 0 is due on receipt.
    pub terms_days: i64,
    /// Billing dates (time entries' days, periods, invoice dates) are counted in this zone.
    pub time_zone: String,
}

impl Default for Company {
    fn default() -> Self {
        Company {
            name: String::new(),
            address: String::new(),
            phone: String::new(),
            email: String::new(),
            tax_number: String::new(),
            payment_instructions: String::new(),
            terms_days: 30,
            time_zone: "America/New_York".into(),
        }
    }
}

pub const LOGO_MAX_BYTES: usize = 2 * 1024 * 1024;

pub fn validate_company(c: &Company) -> Result<(), String> {
    if c.name.trim().is_empty() {
        return Err("Give your company's name; it heads every invoice.".into());
    }
    if c.name.trim().chars().count() > 120 {
        return Err("Keep the company name under 120 characters.".into());
    }
    if c.address.lines().count() > 6 || c.address.chars().count() > 400 {
        return Err("Keep the address to six short lines.".into());
    }
    if c.payment_instructions.chars().count() > 1_000 {
        return Err("Keep the payment instructions under 1,000 characters.".into());
    }
    if !(0..=365).contains(&c.terms_days) {
        return Err("Payment terms are 0 (due on receipt) to 365 days.".into());
    }
    if c.time_zone.trim().parse::<chrono_tz::Tz>().is_err() {
        return Err(format!("{} is not a time zone. Choose one from the list.", c.time_zone.trim()));
    }
    Ok(())
}

/// "Due on receipt", "Net 30".
pub fn fmt_terms(days: i64) -> String {
    if days == 0 { "Due on receipt".into() } else { format!("Net {days}") }
}

/// What kind of picture a logo file is ("png" or "jpeg"), or a plain refusal.
pub fn logo_kind(bytes: &[u8]) -> Result<&'static str, String> {
    if bytes.is_empty() {
        return Err("That file is empty.".into());
    }
    if bytes.len() > LOGO_MAX_BYTES {
        return Err("Choose a logo under 2 MB.".into());
    }
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Ok("png");
    }
    if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return Ok("jpeg");
    }
    Err("Choose a PNG or JPEG picture for the logo.".into())
}

/// Billable minutes at an hourly rate, to the cent (half away from zero).
pub fn hourly_amount(minutes: i64, rate: Cents) -> Cents {
    round_div(minutes as i128 * rate as i128, 60)
}

/// A finished, billable time entry not invoiced yet, and where it bills.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UnbilledTime {
    pub entry_id: Id,
    pub ticket_id: Id,
    /// The ticket's reference, "T-000123".
    pub reference: String,
    pub title: String,
    /// The day the work started, in the billing time zone.
    pub on: String,
    pub work_type_id: Option<Id>,
    pub minutes: i64,
    /// None: no active contract has an hourly line for it.
    pub line: Option<LineRef>,
    /// What it bills at the line's rate; 0 when not covered.
    pub amount: Cents,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rounding_is_half_away_from_zero() {
        // The money rule (#2): nearest cent, halves away from zero, never banker's rounding.
        assert_eq!(round_div(5, 2), 3);
        assert_eq!(round_div(-5, 2), -3);
        assert_eq!(round_div(25, 10), 3);
        assert_eq!(round_div(35, 10), 4, "not to even");
        assert_eq!(round_div(249, 100), 2);
        assert_eq!(round_div(250, 100), 3);
        assert_eq!(round_div(-250, 100), -3);
        assert_eq!(round_div(-249, 100), -2);
        assert_eq!(round_div(0, 7), 0);
        assert_eq!(round_div(14, 7), 2);
    }

    #[test]
    fn money_is_shown_and_read_in_cents() {
        assert_eq!(fmt_money(0), "$0.00");
        assert_eq!(fmt_money(5), "$0.05");
        assert_eq!(fmt_money(123_456), "$1,234.56");
        assert_eq!(fmt_money(100_000_000), "$1,000,000.00");
        assert_eq!(fmt_money(-500), "-$5.00");
        assert_eq!(money_input(123_456), "1234.56");
        for (text, cents) in [("125", 12_500), ("125.5", 12_550), ("$1,234.56", 123_456), (" 0.99 ", 99), (".5", 50), ("0", 0), ("12.", 1200)] {
            assert_eq!(parse_money(text), Ok(cents), "{text}");
        }
        assert!(parse_money("").unwrap_err().contains("Enter an amount"));
        assert!(parse_money("-5").unwrap_err().contains("zero or more"));
        assert!(parse_money("1.234").unwrap_err().contains("two decimals"));
        assert!(parse_money("12a").unwrap_err().contains("not an amount"));
        assert!(parse_money("1.2.3").unwrap_err().contains("not an amount"));
        assert!(parse_money("99999999999").unwrap_err().contains("under"));
    }

    #[test]
    fn services_need_a_name_and_a_sane_rate() {
        let s = Service { id: 0, name: "Remote support".into(), kind: ServiceKind::HourlySupport, method: BillingMethod::Hourly, rate: 12_500, taxable: true, retired: false };
        assert!(validate_service(&s).is_ok());
        assert!(validate_service(&Service { name: " ".into(), ..s.clone() }).unwrap_err().contains("Give the service a name"));
        assert!(validate_service(&Service { rate: -1, ..s.clone() }).is_err());
        assert!(validate_service(&Service { rate: MONEY_MAX + 1, ..s.clone() }).is_err());
        assert_eq!(fmt_rate(12_500, BillingMethod::Hourly), "$125.00 / hour");
        assert_eq!(fmt_rate(9_900, BillingMethod::Fixed), "$99.00 / month");
        for k in ServiceKind::ALL {
            assert_eq!(ServiceKind::from_key(k.key()), Some(k));
        }
        for m in BillingMethod::ALL {
            assert_eq!(BillingMethod::from_key(m.key()), Some(m));
        }
    }

    fn d(s: &str) -> NaiveDate {
        parse_date(s).unwrap()
    }

    fn catalog() -> Vec<Service> {
        vec![
            Service { id: 1, name: "Managed workstation".into(), kind: ServiceKind::ManagedServices, method: BillingMethod::Fixed, rate: 4_500, taxable: true, retired: false },
            Service { id: 2, name: "Remote support".into(), kind: ServiceKind::HourlySupport, method: BillingMethod::Hourly, rate: 12_500, taxable: true, retired: false },
            Service { id: 3, name: "Onsite support".into(), kind: ServiceKind::HourlySupport, method: BillingMethod::Hourly, rate: 15_000, taxable: true, retired: false },
            Service { id: 4, name: "Old plan".into(), kind: ServiceKind::Other, method: BillingMethod::Fixed, rate: 1_000, taxable: true, retired: true },
        ]
    }

    fn line(id: Id, service_id: Id, kind: LineKind, rate: Cents, quantity: i64, work_type_id: Option<Id>) -> ContractLine {
        ContractLine { id, service_id, kind, description: String::new(), rate, quantity, work_type_id, nodes: crate::NodeCard::default() }
    }

    fn contract(id: Id, start: &str, end: Option<&str>, lines: Vec<ContractLine>) -> Contract {
        Contract { id, client_id: 1, name: format!("C{id}"), start_on: start.into(), end_on: end.map(Into::into), currency: CURRENCY.into(), lines }
    }

    #[test]
    fn contracts_are_checked_line_by_line() {
        let cat = catalog();
        let wt = |w: Option<Id>| w.map(|x| format!("work type {x}")).unwrap_or("any other work type".into());
        let ok = contract(0, "2026-09-01", None, vec![line(0, 1, LineKind::Fixed, 4_500, 12, None), line(0, 2, LineKind::Hourly, 12_500, 1, None), line(0, 3, LineKind::Hourly, 15_000, 1, Some(2))]);
        assert!(validate_contract(&ok, &cat, &wt).is_ok());
        assert_eq!(ok.monthly(), 54_000, "12 workstations at $45");
        let bad = |c: Contract| validate_contract(&c, &cat, &wt).unwrap_err();
        assert!(bad(Contract { name: " ".into(), ..ok.clone() }).contains("Give the contract a name"));
        assert!(bad(Contract { client_id: 0, ..ok.clone() }).contains("Choose the client"));
        assert!(bad(Contract { start_on: "Sept 1".into(), ..ok.clone() }).contains("Start date: Sept 1 is not a date"));
        assert!(bad(Contract { end_on: Some("2026-08-31".into()), ..ok.clone() }).contains("before the start"));
        assert!(validate_contract(&Contract { end_on: Some("2026-09-01".into()), ..ok.clone() }, &cat, &wt).is_ok(), "a one-day contract");
        assert!(bad(Contract { currency: "TTD".into(), ..ok.clone() }).contains("USD"));
        let with = |l: ContractLine| Contract { lines: vec![l], ..ok.clone() };
        assert!(bad(with(line(0, 9, LineKind::Fixed, 1, 1, None))).contains("Line 1: choose a service"));
        assert!(bad(with(line(0, 4, LineKind::Fixed, 1, 1, None))).contains("Old plan is retired"));
        assert!(validate_contract(&with(line(7, 4, LineKind::Fixed, 1, 1, None)), &cat, &wt).is_ok(), "a saved line keeps its retired service");
        assert!(bad(with(line(0, 2, LineKind::Fixed, 1, 1, None))).contains("charged hourly"));
        assert!(bad(with(line(0, 1, LineKind::Fixed, 1, 0, None))).contains("quantity is 1 to"));
        assert!(bad(with(line(0, 1, LineKind::Fixed, 1, 1, Some(2)))).contains("only hourly lines"));
        assert!(bad(with(line(0, 2, LineKind::Hourly, 1, 3, None))).contains("not a quantity"));
        assert!(bad(with(line(0, 1, LineKind::Fixed, -1, 1, None))).contains("keep the rate"));
        let twice = Contract { lines: vec![line(0, 2, LineKind::Hourly, 1, 1, Some(2)), line(0, 3, LineKind::Hourly, 1, 1, Some(2))], ..ok.clone() };
        assert!(bad(twice).contains("Two hourly lines bill work type 2"));
        let any_twice = Contract { lines: vec![line(0, 2, LineKind::Hourly, 1, 1, None), line(0, 3, LineKind::Hourly, 1, 1, None)], ..ok.clone() };
        assert!(bad(any_twice).contains("any other work type"));
        assert_eq!(LineKind::for_method(BillingMethod::PerUnit), LineKind::Usage, "#31: per-unit services are counted each month");
    }

    #[test]
    fn contract_dates_are_inclusive() {
        let c = contract(1, "2026-09-01", Some("2026-12-31"), vec![]);
        assert!(!c.active_on(d("2026-08-31")));
        assert!(c.active_on(d("2026-09-01")));
        assert!(c.active_on(d("2026-12-31")), "the end date is the last day billed");
        assert!(!c.active_on(d("2027-01-01")));
        assert_eq!(c.state(d("2026-08-01")), ContractState::Upcoming);
        assert_eq!(c.state(d("2026-12-31")), ContractState::Active);
        assert_eq!(c.state(d("2027-01-01")), ContractState::Ended);
        assert!(contract(1, "2026-09-01", None, vec![]).active_on(d("2099-01-01")));
    }

    #[test]
    fn time_maps_to_the_work_types_line_else_the_catch_all() {
        // Contract 1 (older): remote at $125 for anything, onsite (work type 2) at $150.
        // Contract 2 (newer): project work (work type 3) at $140, and its own catch-all.
        let c1 = contract(1, "2026-01-01", Some("2026-11-30"), vec![line(10, 2, LineKind::Hourly, 12_500, 1, None), line(11, 3, LineKind::Hourly, 15_000, 1, Some(2))]);
        let c2 = contract(2, "2026-06-01", None, vec![line(20, 2, LineKind::Hourly, 14_000, 1, Some(3)), line(21, 2, LineKind::Hourly, 9_900, 1, None)]);
        let cs = [c2.clone(), c1.clone()];
        let at = |w: Option<Id>, day: &str| hourly_line_for(&cs, w, d(day)).map(|r| r.line_id);
        assert_eq!(at(Some(2), "2026-07-01"), Some(11), "onsite has its own line");
        assert_eq!(at(Some(3), "2026-07-01"), Some(20), "an exact line on a newer contract beats an older catch-all");
        assert_eq!(at(Some(1), "2026-07-01"), Some(10), "the older contract's catch-all first");
        assert_eq!(at(None, "2026-07-01"), Some(10), "time without a work type goes to a catch-all");
        assert_eq!(at(Some(1), "2026-03-01"), Some(10));
        assert_eq!(at(Some(3), "2026-03-01"), Some(10), "before contract 2 starts");
        assert_eq!(at(Some(2), "2026-12-01"), Some(21), "after contract 1 ends, contract 2's catch-all");
        assert_eq!(at(Some(2), "2025-12-31"), None, "before any contract: not covered");
        assert_eq!(hourly_line_for(&cs, Some(2), d("2026-07-01")).unwrap().rate, 15_000);
        // Fixed lines never take time.
        let fixed_only = [contract(3, "2026-01-01", None, vec![line(30, 1, LineKind::Fixed, 4_500, 1, None)])];
        assert_eq!(hourly_line_for(&fixed_only, Some(1), d("2026-07-01")), None);
    }

    #[test]
    fn templates_copy_their_lines_as_new_lines() {
        let cat = catalog();
        let wt = |_: Option<Id>| "any other work type".to_string();
        let t = ContractTemplate { id: 5, name: "Essentials".into(), lines: vec![line(51, 1, LineKind::Fixed, 4_500, 5, None), line(52, 2, LineKind::Hourly, 12_500, 1, None)], retired: false };
        assert!(validate_template(&t, &cat, &wt).is_ok());
        assert!(validate_template(&ContractTemplate { name: "".into(), ..t.clone() }, &cat, &wt).unwrap_err().contains("Give the template a name"));
        let copied = lines_from_template(&t);
        assert!(copied.iter().all(|l| l.id == 0), "new lines, not the template's");
        assert_eq!(copied.iter().map(|l| (l.service_id, l.rate, l.quantity)).collect::<Vec<_>>(), vec![(1, 4_500, 5), (2, 12_500, 1)]);
    }

    #[test]
    fn periods_follow_the_clients_schedule_across_month_ends_and_leap_years() {
        let p = |s: &BillingSchedule, day: &str| {
            let x = period_containing(s, d(day));
            (date_text(x.start), date_text(x.end))
        };
        let pair = |a: &str, b: &str| (a.to_string(), b.to_string());
        let monthly = BillingSchedule::default();
        assert_eq!(p(&monthly, "2026-12-14"), pair("2026-12-01", "2027-01-01"));
        assert_eq!(p(&monthly, "2026-12-01"), pair("2026-12-01", "2027-01-01"), "the first day is inside");
        assert_eq!(p(&monthly, "2026-12-31"), pair("2026-12-01", "2027-01-01"));
        // On the 15th: the 14th still belongs to the period that started last month.
        let mid = BillingSchedule { day: 15, ..monthly };
        assert_eq!(p(&mid, "2026-12-14"), pair("2026-11-15", "2026-12-15"));
        assert_eq!(p(&mid, "2027-01-02"), pair("2026-12-15", "2027-01-15"), "across the year end");
        // Day 31: the month's last day where it is shorter, and back to the 31st after.
        let end = BillingSchedule { day: 31, ..monthly };
        assert_eq!(p(&end, "2026-02-10"), pair("2026-01-31", "2026-02-28"));
        assert_eq!(p(&end, "2026-02-28"), pair("2026-02-28", "2026-03-31"));
        assert_eq!(p(&end, "2026-04-30"), pair("2026-04-30", "2026-05-31"));
        assert_eq!(p(&end, "2028-02-29"), pair("2028-02-29", "2028-03-31"), "leap year: the 29th");
        assert_eq!(p(&end, "2028-02-28"), pair("2028-01-31", "2028-02-29"));
        // Day 30 in February.
        let thirty = BillingSchedule { day: 30, ..monthly };
        assert_eq!(p(&thirty, "2026-03-01"), pair("2026-02-28", "2026-03-30"));
        // Quarterly from January: Jan, Apr, Jul, Oct.
        let q = BillingSchedule { frequency: Frequency::Quarterly, day: 1, anchor_month: 1 };
        assert_eq!(p(&q, "2026-12-14"), pair("2026-10-01", "2027-01-01"));
        assert_eq!(p(&q, "2027-01-01"), pair("2027-01-01", "2027-04-01"));
        let q2 = BillingSchedule { anchor_month: 2, ..q };
        assert_eq!(p(&q2, "2027-01-31"), pair("2026-11-01", "2027-02-01"), "quarters from February");
        // Yearly on Feb 29: the 28th in ordinary years.
        let y = BillingSchedule { frequency: Frequency::Annually, day: 29, anchor_month: 2 };
        assert_eq!(p(&y, "2027-06-01"), pair("2027-02-28", "2028-02-29"));
        assert_eq!(p(&y, "2028-02-28"), pair("2027-02-28", "2028-02-29"));
        assert_eq!(p(&y, "2028-02-29"), pair("2028-02-29", "2029-02-28"));
        // Next and previous are the neighbours, with no gap and no overlap.
        let cur = period_containing(&end, d("2026-01-15"));
        let mut x = cur;
        for _ in 0..30 {
            let n = next_period(&end, &x);
            assert_eq!(n.start, x.end);
            assert_eq!(previous_period(&end, &n), x);
            x = n;
        }
        assert_eq!(fmt_period(&period_containing(&monthly, d("2026-12-14"))), "Dec 1 \u{2013} Dec 31, 2026");
        assert_eq!(fmt_period(&period_containing(&mid, d("2027-01-02"))), "Dec 15, 2026 \u{2013} Jan 14, 2027");
        assert!(validate_schedule(&BillingSchedule { day: 0, ..monthly }).is_err());
        assert!(validate_schedule(&BillingSchedule { day: 32, ..monthly }).is_err());
        assert!(validate_schedule(&BillingSchedule { anchor_month: 13, ..monthly }).is_err());
        assert!(validate_schedule(&end).is_ok());
    }

    #[test]
    fn fixed_fees_charge_whole_months_the_contract_is_active_on() {
        let q = BillingSchedule { frequency: Frequency::Quarterly, day: 1, anchor_month: 1 };
        let quarter = period_containing(&q, d("2026-11-01"));
        assert_eq!(month_starts(&q, &quarter).iter().map(|x| date_text(*x)).collect::<Vec<_>>(), vec!["2026-10-01", "2026-11-01", "2026-12-01"]);
        let k = |start: &str, end: Option<&str>| contract(1, start, end, vec![]);
        assert_eq!(months_charged(&k("2026-01-01", None), &q, &quarter), 3);
        assert_eq!(months_charged(&k("2026-11-01", None), &q, &quarter), 2, "starts in the second month");
        assert_eq!(months_charged(&k("2026-11-15", None), &q, &quarter), 1, "no part months: charged from December");
        assert_eq!(months_charged(&k("2026-01-01", Some("2026-11-10")), &q, &quarter), 2, "active on Oct 1 and Nov 1");
        assert_eq!(months_charged(&k("2027-01-01", None), &q, &quarter), 0);
        let monthly = BillingSchedule::default();
        assert_eq!(months_charged(&k("2026-12-01", None), &monthly, &period_containing(&monthly, d("2026-12-20"))), 1);
    }

    #[test]
    fn tax_is_per_line_rounded_half_away_from_zero() {
        // The rule (#2, #17): each line's tax is amount x rate rounded to the cent, halves
        // away from zero; the invoice's tax is the sum of the lines'.
        let ny = Some(88_750); // 8.875%
        assert_eq!(line_tax(10_000, true, ny), 888, "$100.00 x 8.875% = $8.875 -> $8.88 (half away from zero)");
        assert_eq!(line_tax(1_000, true, ny), 89, "$10.00 -> $0.8875 -> $0.89");
        assert_eq!(line_tax(100, true, ny), 9, "$1.00 -> $0.08875 -> $0.09");
        assert_eq!(line_tax(12_345, true, Some(125_000)), 1_543, "Trinidad VAT 12.5% of $123.45 = $15.43125 -> $15.43");
        assert_eq!(line_tax(4, true, Some(125_000)), 1, "$0.04 x 12.5% = half a cent -> 1 cent");
        assert_eq!(line_tax(-10_000, true, ny), -888, "a negative line rounds away from zero too");
        assert_eq!(line_tax(10_000, false, ny), 0, "not taxable");
        assert_eq!(line_tax(10_000, true, None), 0, "client with no region");
        assert_eq!(line_tax(10_000, true, Some(0)), 0);
        // Per line, not on the subtotal: three $0.06 lines at 8.875% are 3 x $0.01 ($0.0053
        // each rounds up), where 8.875% of the $0.18 subtotal would be $0.02.
        let lines = [6, 6, 6];
        let per_line: Cents = lines.iter().map(|a| line_tax(*a, true, ny)).sum();
        assert_eq!(per_line, 3, "each $0.06 line: $0.0053 -> $0.01");
        assert_eq!(line_tax(lines.iter().sum(), true, ny), 2, "on the subtotal it would be $0.02: we print per line");
    }

    #[test]
    fn percentages_read_and_show_exactly() {
        assert_eq!(parse_percent("12.5"), Ok(125_000));
        assert_eq!(parse_percent("8.875%"), Ok(88_750));
        assert_eq!(parse_percent(" 6.625 % "), Ok(66_250));
        assert_eq!(parse_percent("0"), Ok(0));
        assert_eq!(parse_percent("100"), Ok(1_000_000));
        assert!(parse_percent("100.01").unwrap_err().contains("100% or less"));
        assert!(parse_percent("8.87501").unwrap_err().contains("four decimals"));
        assert!(parse_percent("-5").unwrap_err().contains("not a percentage"));
        assert!(parse_percent("").unwrap_err().contains("An empty box"));
        assert_eq!(fmt_percent(125_000), "12.5%");
        assert_eq!(fmt_percent(88_750), "8.875%");
        assert_eq!(fmt_percent(0), "0%");
        assert_eq!(fmt_percent(1_000_000), "100%");
        let r = TaxRegion { id: 0, name: "".into(), rate_ppm: 1, retired: false };
        assert!(validate_tax_region(&r).unwrap_err().contains("Give the tax region a name"));
        assert!(validate_tax_region(&TaxRegion { name: "X".into(), rate_ppm: 1_000_001, ..r }).is_err());
    }

    #[test]
    fn company_record_rules() {
        let c = Company { name: "Example MSP".into(), ..Company::default() };
        assert!(validate_company(&c).is_ok());
        assert!(validate_company(&Company::default()).unwrap_err().contains("company's name"));
        assert!(validate_company(&Company { terms_days: -1, ..c.clone() }).unwrap_err().contains("0 (due on receipt) to 365"));
        assert!(validate_company(&Company { time_zone: "Mars/Base".into(), ..c.clone() }).unwrap_err().contains("not a time zone"));
        assert!(validate_company(&Company { address: "a\nb\nc\nd\ne\nf\ng".into(), ..c.clone() }).unwrap_err().contains("six"));
        assert_eq!(fmt_terms(0), "Due on receipt");
        assert_eq!(fmt_terms(30), "Net 30");
        assert_eq!(logo_kind(b"\x89PNG\r\n\x1a\nrest"), Ok("png"));
        assert_eq!(logo_kind(&[0xFF, 0xD8, 0xFF, 0xE0]), Ok("jpeg"));
        assert!(logo_kind(b"GIF89a").unwrap_err().contains("PNG or JPEG"));
        assert!(logo_kind(&[]).unwrap_err().contains("empty"));
        assert!(logo_kind(&vec![0xFF; LOGO_MAX_BYTES + 1]).unwrap_err().contains("2 MB"));
    }

    #[test]
    fn hourly_amounts_round_to_the_cent() {
        assert_eq!(hourly_amount(60, 12_500), 12_500);
        assert_eq!(hourly_amount(7, 12_500), 1_458, "7/60 of $125 is $14.5833");
        assert_eq!(hourly_amount(1, 30), 1, "half a cent rounds up, away from zero");
        assert_eq!(hourly_amount(1, 29), 0);
        assert_eq!(hourly_amount(90, 13_333), 20_000, "1.5 h at $133.33 is $199.995");
        assert_eq!(hourly_amount(0, 12_500), 0);
    }

    #[test]
    fn dates_and_counts() {
        assert_eq!(date_text(d("2026-02-03")), "2026-02-03");
        assert!(parse_date("2026-02-30").unwrap_err().contains("not a date"));
        assert!(parse_date("").unwrap_err().contains("An empty box"));
        // 2026-12-15 03:00 UTC is still the 14th in New York.
        assert_eq!(date_in_zone("America/New_York", 1_797_303_600), d("2026-12-14"));
        assert_eq!(date_in_zone("UTC", 1_797_303_600), d("2026-12-15"));
        assert_eq!(date_in_zone("Not/AZone", 1_797_303_600), d("2026-12-15"));
        assert_eq!(fmt_date_short(d("2026-12-04")), "Dec 4, 2026");
        assert_eq!(fmt_date_long(d("2026-12-04")), "December 4, 2026");
        assert_eq!(parse_count("12", "quantity", 100), Ok(12));
        assert!(parse_count("0", "quantity", 100).unwrap_err().contains("1 to 100"));
        assert!(parse_count("1.5", "quantity", 100).is_err());
    }
}
