//! Invoices (#19): what a draft charges for a client's billing period, totals, and the rules
//! for finalizing. Storage, numbering and locking live in the store; this is the arithmetic.
//!
//! The rules, each with a test below:
//! - Fixed fees: one charge per contract line per month slice of the period the contract is
//!   active on (`months_charged`), never a month already charged on another invoice.
//! - Hourly time: the client's finished billable time up to the period's end that is not on an
//!   invoice yet and that a contract line covers; summed per contract line, then priced once
//!   (minutes x rate / 60, rounded to the cent half away from zero).
//! - Tax: per line (`line_tax`); the invoice's tax is the sum of the lines'.
//! - A draft can be finalized when it has at least one line and its total is not negative.

use crate::billing::*;
use crate::{Id, Ts};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InvoiceState {
    Draft,
    Finalized,
}

impl InvoiceState {
    pub fn key(self) -> &'static str {
        match self {
            InvoiceState::Draft => "draft",
            InvoiceState::Finalized => "finalized",
        }
    }
    pub fn from_key(s: &str) -> Option<InvoiceState> {
        [InvoiceState::Draft, InvoiceState::Finalized].into_iter().find(|x| x.key() == s)
    }
    pub fn label(self) -> &'static str {
        match self {
            InvoiceState::Draft => "Draft",
            InvoiceState::Finalized => "Finalized",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InvoiceLineKind {
    /// A contract's monthly fee: quantity is seats x months, unit price per seat per month.
    Fixed,
    /// Time: quantity is minutes, unit price per hour.
    Hourly,
    /// Typed on the draft: quantity 1, unit price is the amount.
    Manual,
}

impl InvoiceLineKind {
    pub fn key(self) -> &'static str {
        match self {
            InvoiceLineKind::Fixed => "fixed",
            InvoiceLineKind::Hourly => "hourly",
            InvoiceLineKind::Manual => "manual",
        }
    }
    pub fn from_key(s: &str) -> Option<InvoiceLineKind> {
        [InvoiceLineKind::Fixed, InvoiceLineKind::Hourly, InvoiceLineKind::Manual].into_iter().find(|x| x.key() == s)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InvoiceLine {
    pub id: Id,
    pub kind: InvoiceLineKind,
    pub description: String,
    pub contract_line_id: Option<Id>,
    pub quantity: i64,
    pub unit_price: Cents,
    pub amount: Cents,
    pub taxable: bool,
    pub tax: Cents,
}

impl InvoiceLine {
    /// The quantity as printed, given how many months a fixed line charges.
    pub fn quantity_for(&self, months: i64) -> String {
        self.quantity_text(if self.kind == InvoiceLineKind::Fixed { self.quantity / months.max(1) } else { 1 })
    }
    /// "$45.00/mo", "$125.00/h", "$100.00".
    pub fn price_text(&self) -> String {
        match self.kind {
            InvoiceLineKind::Fixed => format!("{}/mo", fmt_money(self.unit_price)),
            InvoiceLineKind::Hourly => format!("{}/h", fmt_money(self.unit_price)),
            InvoiceLineKind::Manual => fmt_money(self.unit_price),
        }
    }
    /// "8 x 3 months", "3.50 h", "1".
    pub fn quantity_text(&self, seats: i64) -> String {
        match self.kind {
            InvoiceLineKind::Fixed => {
                let months = if seats > 0 { self.quantity / seats } else { self.quantity };
                let m = if months == 1 { "1 month".to_string() } else { format!("{months} months") };
                if seats == 1 { m } else { format!("{seats} \u{d7} {m}") }
            }
            InvoiceLineKind::Hourly => format!("{} h", crate::fmt_hours(self.quantity)),
            InvoiceLineKind::Manual => self.quantity.to_string(),
        }
    }
}


#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Totals {
    pub subtotal: Cents,
    pub tax: Cents,
    pub total: Cents,
}

pub fn totals(lines: &[InvoiceLine]) -> Totals {
    let subtotal = lines.iter().map(|l| l.amount).sum();
    let tax = lines.iter().map(|l| l.tax).sum();
    Totals { subtotal, tax, total: subtotal + tax }
}

/// Our company and the client as printed on the invoice; frozen at finalize.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct InvoiceParties {
    pub from_name: String,
    pub from_address: String,
    pub from_phone: String,
    pub from_email: String,
    pub from_tax_number: String,
    pub payment_instructions: String,
    pub bill_to: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Invoice {
    pub id: Id,
    pub client_id: Id,
    /// Given at finalize: "INV-00001". None on drafts.
    pub number: Option<String>,
    pub state: InvoiceState,
    pub period_start: String,
    /// The period's last day, inclusive.
    pub period_end: String,
    pub issued_on: Option<String>,
    pub due_on: Option<String>,
    /// Always "USD" for now (#2).
    pub currency: String,
    pub tax_region: String,
    pub tax_rate_ppm: i64,
    pub parties: InvoiceParties,
    pub lines: Vec<InvoiceLine>,
    pub totals: Totals,
}

/// An invoice in a list.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InvoiceSummary {
    pub id: Id,
    pub client_id: Id,
    pub client: String,
    pub number: Option<String>,
    pub state: InvoiceState,
    pub period_start: String,
    pub period_end: String,
    pub issued_on: Option<String>,
    pub due_on: Option<String>,
    pub total: Cents,
    /// Payments recorded against it (#21).
    pub paid: Cents,
    /// Credit notes and credit on account that settled part of it (#34).
    pub credited: Cents,
}

/// "INV-00001": a number in the default look.
pub fn fmt_invoice_number(n: i64) -> String {
    InvoiceNumbering::default().format(n)
}

/// How invoice numbers look and where the next one starts (#45). A finalized invoice keeps
/// the number text it was issued with; changing the look only affects invoices finalized later.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InvoiceNumbering {
    pub prefix: String,
    pub digits: u32,
    /// The number the next finalized invoice takes.
    pub next: i64,
}

impl Default for InvoiceNumbering {
    fn default() -> Self {
        InvoiceNumbering { prefix: "INV-".into(), digits: 5, next: 1 }
    }
}

pub const INVOICE_NEXT_MAX: i64 = 999_999_999;

impl InvoiceNumbering {
    /// "INV-00042"; numbers longer than `digits` are shown whole.
    pub fn format(&self, number: i64) -> String {
        format!("{}{:0w$}", self.prefix, number, w = self.digits as usize)
    }

    /// The number the next finalized invoice will carry.
    pub fn next_ref(&self) -> String {
        self.format(self.next)
    }
}

/// Refusals for the invoice number setting. `last_issued` is the highest number already given
/// (0 when none): the next number must be above it, so numbers stay unique and, from there on,
/// without gaps. A next number raised but not used yet may be lowered again, never to or below it.
pub fn validate_invoice_numbering(n: &InvoiceNumbering, last_issued: i64) -> Result<(), String> {
    validate_document_numbering(n, last_issued, "invoice")
}

/// The same rules for any gap-free document sequence (invoices, credit notes #34); `what` names it.
pub fn validate_document_numbering(n: &InvoiceNumbering, last_issued: i64, what: &str) -> Result<(), String> {
    use crate::{DIGITS_MAX, PREFIX_MAX};
    if n.prefix.chars().count() > PREFIX_MAX {
        return Err(format!("Keep the prefix to {PREFIX_MAX} characters or fewer."));
    }
    if !n.prefix.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '#')) {
        return Err(format!("Use letters, digits, - _ or # in the prefix (no spaces or slashes; the {what} number names its PDF file)."));
    }
    if n.prefix.ends_with(|c: char| c.is_ascii_digit()) {
        return Err("End the prefix with a letter or a mark, not a digit, so the number stays readable.".into());
    }
    if !(1..=DIGITS_MAX).contains(&n.digits) {
        return Err(format!("Choose between 1 and {DIGITS_MAX} digits."));
    }
    if n.next < 1 {
        return Err("The next number must be 1 or more.".into());
    }
    if n.next > INVOICE_NEXT_MAX {
        return Err("The next number must be 999,999,999 or less.".into());
    }
    if n.next <= last_issued {
        return Err(format!(
            "The next number must be above {last_issued}, the last {what} number issued; numbers already given cannot be used again."
        ));
    }
    Ok(())
}

/// A line the draft will charge, with what it bills: the month slices of a fixed fee, or the
/// time entries of an hourly line.
#[derive(Debug, Clone, PartialEq)]
pub struct DraftLine {
    pub line: InvoiceLine,
    pub months: Vec<NaiveDate>,
    pub entries: Vec<Id>,
}

fn service_of(services: &[Service], id: Id) -> Option<&Service> {
    services.iter().find(|s| s.id == id)
}

pub(crate) fn line_text(l: &ContractLine, services: &[Service]) -> String {
    if !l.description.trim().is_empty() {
        l.description.trim().to_string()
    } else {
        service_of(services, l.service_id).map(|s| s.name.clone()).unwrap_or_else(|| "Service".into())
    }
}

/// What a new draft for `period` charges (see the module rules). `charged(line, month)` says
/// whether a fixed or usage line's month is already on an invoice; `unbilled` is the client's
/// time not on an invoice, up to the period's end; `usage(line, month)` is the count a usage
/// line bills for a month (#31; None or 0 bills nothing).
#[allow(clippy::too_many_arguments)]
pub fn draft_lines(
    contracts: &[Contract],
    schedule: &BillingSchedule,
    period: &Period,
    charged: &dyn Fn(Id, NaiveDate) -> bool,
    unbilled: &[UnbilledTime],
    services: &[Service],
    tax_rate: Option<i64>,
    usage: &dyn Fn(Id, NaiveDate) -> Option<i64>,
) -> Vec<DraftLine> {
    let mut ordered: Vec<&Contract> = contracts.iter().collect();
    ordered.sort_by(|a, b| a.start_on.cmp(&b.start_on).then(a.id.cmp(&b.id)));
    let taxable = |service: Id| service_of(services, service).is_none_or(|s| s.taxable);
    let mut out = vec![];
    for c in &ordered {
        for l in c.lines.iter().filter(|l| l.kind == LineKind::Fixed) {
            let months: Vec<NaiveDate> = month_starts(schedule, period).into_iter().filter(|m| c.active_on(*m) && !charged(l.id, *m)).collect();
            if months.is_empty() {
                continue;
            }
            let quantity = l.quantity * months.len() as i64;
            let amount = l.rate * quantity;
            let t = taxable(l.service_id);
            out.push(DraftLine {
                line: InvoiceLine {
                    id: 0,
                    kind: InvoiceLineKind::Fixed,
                    description: line_text(l, services),
                    contract_line_id: Some(l.id),
                    quantity,
                    unit_price: l.rate,
                    amount,
                    taxable: t,
                    tax: line_tax(amount, t, tax_rate),
                },
                months,
                entries: vec![],
            });
        }
    }
    // Usage lines (#31): each month of the period on its own line, at that month's count.
    for c in &ordered {
        for l in c.lines.iter().filter(|l| l.kind == LineKind::Usage) {
            for m in month_starts(schedule, period).into_iter().filter(|m| c.active_on(*m) && !charged(l.id, *m)) {
                let units = usage(l.id, m).unwrap_or(0);
                if units <= 0 {
                    continue;
                }
                let amount = l.rate * units;
                let t = taxable(l.service_id);
                out.push(DraftLine {
                    line: InvoiceLine {
                        id: 0,
                        kind: InvoiceLineKind::Fixed,
                        description: format!("{}, {}", line_text(l, services), crate::fmt_usage_month(&crate::usage_month(m))),
                        contract_line_id: Some(l.id),
                        quantity: units,
                        unit_price: l.rate,
                        amount,
                        taxable: t,
                        tax: line_tax(amount, t, tax_rate),
                    },
                    months: vec![m],
                    entries: vec![],
                });
            }
        }
    }
    for c in &ordered {
        for l in c.lines.iter().filter(|l| l.kind == LineKind::Hourly) {
            let mine: Vec<&UnbilledTime> = unbilled.iter().filter(|u| u.line.as_ref().is_some_and(|r| r.line_id == l.id)).collect();
            if mine.is_empty() {
                continue;
            }
            let minutes: i64 = mine.iter().map(|u| u.minutes).sum();
            let amount = hourly_amount(minutes, l.rate);
            let t = taxable(l.service_id);
            out.push(DraftLine {
                line: InvoiceLine {
                    id: 0,
                    kind: InvoiceLineKind::Hourly,
                    description: line_text(l, services),
                    contract_line_id: Some(l.id),
                    quantity: minutes,
                    unit_price: l.rate,
                    amount,
                    taxable: t,
                    tax: line_tax(amount, t, tax_rate),
                },
                months: vec![],
                entries: mine.iter().map(|u| u.entry_id).collect(),
            });
        }
    }
    out
}

/// A line typed on a draft.
pub fn manual_line(description: &str, amount: Cents, taxable: bool, tax_rate: Option<i64>) -> Result<InvoiceLine, String> {
    let d = description.trim();
    if d.is_empty() {
        return Err("Describe the line.".into());
    }
    if d.chars().count() > DESCRIPTION_MAX {
        return Err(format!("Keep the description under {DESCRIPTION_MAX} characters."));
    }
    if amount.abs() > MONEY_MAX {
        return Err("That amount is too large.".into());
    }
    Ok(InvoiceLine {
        id: 0,
        kind: InvoiceLineKind::Manual,
        description: d.into(),
        contract_line_id: None,
        quantity: 1,
        unit_price: amount,
        amount,
        taxable,
        tax: line_tax(amount, taxable, tax_rate),
    })
}

/// Refusals for finalizing, in plain words.
pub fn validate_finalize(inv: &Invoice) -> Result<(), String> {
    if inv.state != InvoiceState::Draft {
        return Err("This invoice is already finalized; it cannot change.".into());
    }
    if inv.lines.is_empty() {
        return Err("An invoice needs at least one line before it is finalized.".into());
    }
    if totals(&inv.lines).total < 0 {
        return Err("The total is below zero. Remove the line or change it; to credit an invoice already sent, issue a credit note against it.".into());
    }
    Ok(())
}

/// The due date: the issue date plus the payment terms.
pub fn due_date(issued: NaiveDate, terms_days: i64) -> NaiveDate {
    issued + chrono::Duration::days(terms_days)
}

// ---------------------------------------------------------------- payments and ageing (#21)

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PaymentMethod {
    Ach,
    Check,
    Card,
    Cash,
    Other,
}

impl PaymentMethod {
    pub const ALL: [PaymentMethod; 5] = [PaymentMethod::Ach, PaymentMethod::Check, PaymentMethod::Card, PaymentMethod::Cash, PaymentMethod::Other];
    pub fn key(self) -> &'static str {
        match self {
            PaymentMethod::Ach => "ach",
            PaymentMethod::Check => "check",
            PaymentMethod::Card => "card",
            PaymentMethod::Cash => "cash",
            PaymentMethod::Other => "other",
        }
    }
    pub fn from_key(s: &str) -> Option<PaymentMethod> {
        PaymentMethod::ALL.into_iter().find(|x| x.key() == s)
    }
    pub fn label(self) -> &'static str {
        match self {
            PaymentMethod::Ach => "ACH / bank transfer",
            PaymentMethod::Check => "Check",
            PaymentMethod::Card => "Card",
            PaymentMethod::Cash => "Cash",
            PaymentMethod::Other => "Other",
        }
    }
}

/// Money received against an invoice.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Payment {
    pub id: Id,
    pub client_id: Id,
    pub invoice_id: Id,
    pub received_on: String,
    pub amount: Cents,
    pub method: PaymentMethod,
    /// Check number, transfer reference.
    pub reference: String,
    /// Always "USD" for now (#2).
    pub currency: String,
}

/// Refusals for a payment against an invoice with `balance` still owed, in plain words.
pub fn validate_payment(inv: &InvoiceSummary, amount: Cents, received_on: NaiveDate, today: NaiveDate) -> Result<(), String> {
    if inv.state != InvoiceState::Finalized {
        return Err("Finalize the invoice before recording a payment against it.".into());
    }
    let balance = inv.owed();
    if balance <= 0 {
        return Err(format!("{} is already paid in full.", inv.number.clone().unwrap_or_default()));
    }
    if amount <= 0 {
        return Err("A payment is more than $0.00.".into());
    }
    if received_on > today {
        return Err("The payment date is after today.".into());
    }
    if inv.issued_on.as_deref().and_then(|d| parse_date(d).ok()).is_some_and(|i| received_on < i) {
        return Err("The payment date is before the invoice date.".into());
    }
    Ok(())
}

/// How late money is: by days past the due date on `today`. Due today or later is Current;
/// 1-30 days late; 31-60; more than 60.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgeBucket {
    Current,
    Days1To30,
    Days31To60,
    Over60,
}

pub fn age_bucket(due: NaiveDate, today: NaiveDate) -> AgeBucket {
    match (today - due).num_days() {
        d if d <= 0 => AgeBucket::Current,
        1..=30 => AgeBucket::Days1To30,
        31..=60 => AgeBucket::Days31To60,
        _ => AgeBucket::Over60,
    }
}

/// Money owed, by age.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Ageing {
    pub current: Cents,
    pub days_1_30: Cents,
    pub days_31_60: Cents,
    pub over_60: Cents,
    pub total: Cents,
}

impl Ageing {
    pub fn add(&mut self, bucket: AgeBucket, amount: Cents) {
        match bucket {
            AgeBucket::Current => self.current += amount,
            AgeBucket::Days1To30 => self.days_1_30 += amount,
            AgeBucket::Days31To60 => self.days_31_60 += amount,
            AgeBucket::Over60 => self.over_60 += amount,
        }
        self.total += amount;
    }
}

/// What finalized invoices still owe, by age on `today` (drafts owe nothing yet).
pub fn ageing(invoices: &[InvoiceSummary], today: NaiveDate) -> Ageing {
    let mut a = Ageing::default();
    for i in invoices.iter().filter(|i| i.state == InvoiceState::Finalized) {
        let owed = i.owed();
        if owed <= 0 {
            continue;
        }
        let due = i.due_on.as_deref().and_then(|d| parse_date(d).ok()).unwrap_or(today);
        a.add(age_bucket(due, today), owed);
    }
    a
}

/// The first moment of a day in a time zone, as unix seconds (UTC midnight when the zone is
/// unknown). Time "up to the end of the period" is time that started before this moment of
/// the day after the period.
pub fn day_start(tz: &str, d: NaiveDate) -> Ts {
    use chrono::TimeZone;
    let midnight = d.and_hms_opt(0, 0, 0).unwrap_or_default();
    match tz.parse::<chrono_tz::Tz>() {
        Ok(z) => z
            .from_local_datetime(&midnight)
            .earliest()
            .or_else(|| (1..=180).find_map(|m| z.from_local_datetime(&(midnight + chrono::Duration::minutes(m))).earliest()))
            .map(|x| x.timestamp())
            .unwrap_or_else(|| midnight.and_utc().timestamp()),
        Err(_) => midnight.and_utc().timestamp(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> NaiveDate {
        parse_date(s).unwrap()
    }

    fn services() -> Vec<Service> {
        let s = |id, name: &str, method, rate, taxable| Service { id, name: name.into(), kind: ServiceKind::Other, method, rate, taxable, retired: false };
        vec![
            s(1, "Managed workstation", BillingMethod::Fixed, 4_500, true),
            s(2, "Remote support", BillingMethod::Hourly, 12_500, false),
            s(3, "Onsite support", BillingMethod::Hourly, 15_000, false),
        ]
    }

    fn cl(id: Id, service: Id, kind: LineKind, rate: Cents, qty: i64, wt: Option<Id>) -> ContractLine {
        ContractLine { id, service_id: service, kind, description: String::new(), rate, quantity: qty, work_type_id: wt, nodes: crate::NodeCard::default() }
    }

    fn contract(start: &str, end: Option<&str>) -> Contract {
        Contract {
            id: 1,
            client_id: 1,
            name: "Plan".into(),
            start_on: start.into(),
            end_on: end.map(Into::into),
            currency: CURRENCY.into(),
            lines: vec![cl(11, 1, LineKind::Fixed, 4_500, 8, None), cl(12, 2, LineKind::Hourly, 12_500, 1, None), cl(13, 3, LineKind::Hourly, 15_000, 1, Some(2))],
        }
    }

    fn time(id: Id, line: Id, rate: Cents, minutes: i64) -> UnbilledTime {
        UnbilledTime {
            entry_id: id,
            ticket_id: 1,
            reference: "T-1".into(),
            title: "x".into(),
            on: "2026-12-02".into(),
            work_type_id: None,
            minutes,
            line: Some(LineRef { contract_id: 1, line_id: line, rate }),
            amount: hourly_amount(minutes, rate),
        }
    }

    #[test]
    fn a_draft_charges_fixed_fees_by_month_and_time_by_line() {
        let monthly = BillingSchedule::default();
        let p = period_containing(&monthly, d("2026-12-14"));
        let k = contract("2026-09-01", None);
        let unbilled = vec![time(1, 12, 12_500, 45), time(2, 12, 12_500, 20), time(3, 13, 15_000, 90), UnbilledTime { line: None, ..time(4, 0, 0, 600) }];
        let none = |_: Id, _: NaiveDate| false;
        let lines = draft_lines(&[k.clone()], &monthly, &p, &none, &unbilled, &services(), Some(88_750), &|_, _| None);
        assert_eq!(lines.len(), 3);
        let fixed = &lines[0];
        assert_eq!((fixed.line.kind, fixed.line.quantity, fixed.line.unit_price, fixed.line.amount), (InvoiceLineKind::Fixed, 8, 4_500, 36_000));
        assert_eq!(fixed.line.tax, 3_195, "8.875% of $360.00 = $31.95");
        assert_eq!(fixed.months, vec![d("2026-12-01")]);
        assert_eq!(fixed.line.description, "Managed workstation", "empty description: the service's name");
        let remote = &lines[1];
        assert_eq!((remote.line.quantity, remote.line.amount, remote.line.tax), (65, 13_542, 0), "65 minutes at $125 = $135.4166 -> $135.42; labour untaxed");
        assert_eq!(remote.entries, vec![1, 2]);
        assert_eq!(lines[2].line.amount, 22_500);
        assert!(lines.iter().all(|l| !l.entries.contains(&4)), "time no contract covers is not billed");
        // Summed then priced: 3 x 7 minutes at $125 is 21 minutes = $43.75, not 3 x $14.58.
        let sevens = vec![time(5, 12, 12_500, 7), time(6, 12, 12_500, 7), time(7, 12, 12_500, 7)];
        let l = draft_lines(&[k.clone()], &monthly, &p, &none, &sevens, &services(), None, &|_, _| None);
        assert_eq!(l[1].line.amount, 4_375);
        let t = totals(&lines.iter().map(|x| x.line.clone()).collect::<Vec<_>>());
        assert_eq!(t, Totals { subtotal: 36_000 + 13_542 + 22_500, tax: 3_195, total: 36_000 + 13_542 + 22_500 + 3_195 });
    }

    #[test]
    fn usage_lines_bill_each_months_count_once() {
        // #31: Microsoft 365 at $12.50 a seat, quarterly client: one line per month at its count.
        let mut svc = services();
        svc.push(Service { id: 4, name: "Microsoft 365".into(), kind: ServiceKind::Licences, method: BillingMethod::PerUnit, rate: 1_250, taxable: true, retired: false });
        let q = BillingSchedule { frequency: Frequency::Quarterly, day: 1, anchor_month: 1 };
        let p = period_containing(&q, d("2026-11-10"));
        let k = Contract { lines: vec![cl(21, 4, LineKind::Usage, 1_250, 10, None)], ..contract("2026-09-01", None) };
        let counts = |line: Id, m: NaiveDate| -> Option<i64> {
            assert_eq!(line, 21);
            match m.month() {
                10 => Some(10),
                11 => Some(12),
                _ => Some(0),
            }
        };
        let none = |_: Id, _: NaiveDate| false;
        let l = draft_lines(&[k.clone()], &q, &p, &none, &[], &svc, Some(88_750), &counts);
        assert_eq!(l.len(), 2, "December's count is 0: nothing billed for it");
        assert_eq!((l[0].line.description.as_str(), l[0].line.quantity, l[0].line.unit_price, l[0].line.amount), ("Microsoft 365, October 2026", 10, 1_250, 12_500));
        assert_eq!((l[1].line.quantity, l[1].line.amount, l[1].months.clone()), (12, 15_000, vec![d("2026-11-01")]));
        assert_eq!(l[1].line.tax, 1_331, "8.875% of $150.00 = $13.3125 -> $13.31");
        assert_eq!(l[0].line.quantity_for(1), "10 \u{d7} 1 month");
        // October already billed: only November; no count at all: nothing.
        let oct = |line: Id, m: NaiveDate| line == 21 && m == d("2026-10-01");
        let l = draft_lines(&[k.clone()], &q, &p, &oct, &[], &svc, None, &counts);
        assert_eq!(l.iter().map(|x| x.line.quantity).collect::<Vec<_>>(), vec![12]);
        assert!(draft_lines(&[k], &q, &p, &none, &[], &svc, None, &|_, _| None).is_empty());
    }

    #[test]
    fn fixed_months_are_charged_once_and_only_while_active() {
        let q = BillingSchedule { frequency: Frequency::Quarterly, day: 1, anchor_month: 1 };
        let p = period_containing(&q, d("2026-11-10"));
        let k = contract("2026-11-01", None);
        let none = |_: Id, _: NaiveDate| false;
        let l = draft_lines(&[k.clone()], &q, &p, &none, &[], &services(), None, &|_, _| None);
        assert_eq!(l.len(), 1);
        assert_eq!((l[0].line.quantity, l[0].line.amount), (16, 72_000), "Nov and Dec: 8 seats x 2 months");
        assert_eq!(l[0].line.quantity_text(8), "8 \u{d7} 2 months");
        assert_eq!(l[0].line.quantity_for(2), "8 \u{d7} 2 months");
        assert_eq!(l[0].line.price_text(), "$45.00/mo");
        // November already on another invoice: only December.
        let nov = |line: Id, m: NaiveDate| line == 11 && m == d("2026-11-01");
        let l = draft_lines(&[k.clone()], &q, &p, &nov, &[], &services(), None, &|_, _| None);
        assert_eq!(l[0].months, vec![d("2026-12-01")]);
        // Everything charged: nothing to bill.
        let all = |_: Id, _: NaiveDate| true;
        assert!(draft_lines(&[k], &q, &p, &all, &[], &services(), None, &|_, _| None).is_empty());
        // Ended before the period: nothing.
        assert!(draft_lines(&[contract("2026-01-01", Some("2026-09-30"))], &q, &p, &none, &[], &services(), None, &|_, _| None).is_empty());
    }

    #[test]
    fn money_owed_by_age_counts_part_payments() {
        let today = d("2026-12-14");
        assert_eq!(age_bucket(d("2026-12-14"), today), AgeBucket::Current, "due today is current");
        assert_eq!(age_bucket(d("2027-01-13"), today), AgeBucket::Current);
        assert_eq!(age_bucket(d("2026-12-13"), today), AgeBucket::Days1To30, "one day late");
        assert_eq!(age_bucket(d("2026-11-14"), today), AgeBucket::Days1To30, "30 days late");
        assert_eq!(age_bucket(d("2026-11-13"), today), AgeBucket::Days31To60, "31 days late");
        assert_eq!(age_bucket(d("2026-10-15"), today), AgeBucket::Days31To60, "60 days late");
        assert_eq!(age_bucket(d("2026-10-14"), today), AgeBucket::Over60, "61 days late");
        let inv = |id: Id, due: &str, total: Cents, paid: Cents, state: InvoiceState| InvoiceSummary {
            id,
            client_id: 1,
            client: "Acme".into(),
            number: Some(fmt_invoice_number(id)),
            state,
            period_start: String::new(),
            period_end: String::new(),
            issued_on: Some("2026-09-01".into()),
            due_on: Some(due.into()),
            total,
            paid,
            credited: 0,
        };
        let list = vec![
            inv(1, "2027-01-13", 10_000, 0, InvoiceState::Finalized),
            inv(2, "2026-12-01", 20_000, 5_000, InvoiceState::Finalized), // part paid: $150 owed, 13 days late
            inv(3, "2026-11-01", 30_000, 30_000, InvoiceState::Finalized), // paid: nothing owed
            inv(4, "2026-10-31", 40_000, 39_999, InvoiceState::Finalized), // one cent owed, 44 days late
            inv(5, "2026-09-30", 50_000, 0, InvoiceState::Finalized),
            inv(6, "2026-09-30", 99_999, 0, InvoiceState::Draft), // drafts owe nothing
        ];
        assert_eq!(ageing(&list, today), Ageing { current: 10_000, days_1_30: 15_000, days_31_60: 1, over_60: 50_000, total: 75_001 });
        // Payment refusals.
        let open = &list[1];
        assert!(validate_payment(open, 15_000, today, today).is_ok(), "the exact balance");
        assert!(validate_payment(open, 15_001, today, today).is_ok(), "an overpayment: the rest is credit on account (#34)");
        assert!(validate_payment(open, 0, today, today).unwrap_err().contains("more than $0.00"));
        assert!(validate_payment(open, 100, d("2026-12-15"), today).unwrap_err().contains("after today"));
        assert!(validate_payment(open, 100, d("2026-08-31"), today).unwrap_err().contains("before the invoice date"));
        assert!(validate_payment(&list[2], 1, today, today).unwrap_err().contains("paid in full"));
        assert!(validate_payment(&list[5], 1, today, today).unwrap_err().contains("Finalize"));
    }

    #[test]
    fn invoice_numbering_formats_and_only_moves_above_the_last_issued() {
        let def = InvoiceNumbering::default();
        assert_eq!((def.prefix.as_str(), def.digits, def.next), ("INV-", 5, 1));
        let syn = InvoiceNumbering { prefix: "SYN-".into(), digits: 6, next: 12_000 };
        assert_eq!(syn.format(12_000), "SYN-012000");
        assert_eq!(syn.next_ref(), "SYN-012000");
        assert_eq!(InvoiceNumbering { prefix: "INV".into(), digits: 2, next: 1 }.format(1234), "INV1234", "longer numbers are shown whole");
        assert_eq!(InvoiceNumbering { prefix: String::new(), digits: 1, next: 7 }.next_ref(), "7");
        // Raising above the last issued is fine; at or below it is refused with a sentence.
        assert!(validate_invoice_numbering(&syn, 41).is_ok());
        assert!(validate_invoice_numbering(&InvoiceNumbering { next: 42, ..syn.clone() }, 41).is_ok());
        let low = validate_invoice_numbering(&InvoiceNumbering { next: 41, ..syn.clone() }, 41).unwrap_err();
        assert_eq!(low, "The next number must be above 41, the last invoice number issued; numbers already given cannot be used again.");
        assert!(validate_invoice_numbering(&InvoiceNumbering { next: 3, ..syn.clone() }, 41).unwrap_err().contains("above 41"));
        // Nothing issued yet: any number from 1 up.
        assert!(validate_invoice_numbering(&InvoiceNumbering { next: 1, ..syn.clone() }, 0).is_ok());
        assert!(validate_invoice_numbering(&InvoiceNumbering { next: 0, ..syn.clone() }, 0).unwrap_err().contains("1 or more"));
        assert!(validate_invoice_numbering(&InvoiceNumbering { next: INVOICE_NEXT_MAX + 1, ..syn.clone() }, 0).unwrap_err().contains("999,999,999"));
        let bad = |prefix: &str, digits| validate_invoice_numbering(&InvoiceNumbering { prefix: prefix.into(), digits, next: 1 }, 0).unwrap_err();
        assert!(bad("INV2", 5).contains("not a digit"));
        assert!(bad("IN V", 5).contains("no spaces"));
        assert!(bad("INV/", 5).contains("no spaces or slashes"), "the number names the PDF file");
        assert!(bad("ABCDEFGHIJK", 5).contains("10 characters"));
        assert!(bad("INV-", 0).contains("between 1 and 10"));
        assert!(bad("INV-", 11).contains("between 1 and 10"));
        assert!(validate_invoice_numbering(&def, 0).is_ok());
    }

    #[test]
    fn finalize_rules_and_manual_lines() {
        let line = manual_line(" Setup fee ", 10_000, true, Some(125_000)).unwrap();
        assert_eq!((line.description.as_str(), line.amount, line.tax), ("Setup fee", 10_000, 1_250));
        assert!(manual_line("  ", 1, true, None).unwrap_err().contains("Describe"));
        let inv = Invoice {
            id: 1,
            client_id: 1,
            number: None,
            state: InvoiceState::Draft,
            period_start: "2026-12-01".into(),
            period_end: "2026-12-31".into(),
            issued_on: None,
            due_on: None,
            currency: CURRENCY.into(),
            tax_region: String::new(),
            tax_rate_ppm: 0,
            parties: InvoiceParties::default(),
            lines: vec![],
            totals: Totals::default(),
        };
        assert!(validate_finalize(&inv).unwrap_err().contains("at least one line"));
        let credit = manual_line("Goodwill", -20_000, false, None).unwrap();
        assert!(validate_finalize(&Invoice { lines: vec![line.clone(), credit], ..inv.clone() }).unwrap_err().contains("below zero"));
        assert!(validate_finalize(&Invoice { lines: vec![line.clone()], ..inv.clone() }).is_ok());
        assert!(validate_finalize(&Invoice { lines: vec![line], state: InvoiceState::Finalized, ..inv }).unwrap_err().contains("cannot change"));
        assert_eq!(due_date(d("2026-12-14"), 30), d("2027-01-13"));
        assert_eq!(due_date(d("2026-12-14"), 0), d("2026-12-14"));
        assert_eq!(fmt_invoice_number(7), "INV-00007");
        assert_eq!(InvoiceNumbering::default().format(7), "INV-00007", "the first version's look is the default");
        assert_eq!(crate::fmt_hours(210), "3.50");
        assert_eq!(crate::fmt_hours(7), "0.12", "7 minutes = 0.1166 h, half away from zero");
        assert_eq!(crate::fmt_hours(65), "1.08");
        // Day start in New York: 05:00 UTC in winter.
        assert_eq!(day_start("America/New_York", d("2027-01-01")), 1_798_779_600);
    }
}
