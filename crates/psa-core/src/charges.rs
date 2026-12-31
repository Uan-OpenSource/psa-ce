//! Charge items and ticket charges (#50). A charge item is something billed by itself, with a
//! cost and a price: labour by the hour (Labor, Rush labor, Contract labor) or a fixed charge
//! (Trip charge, a part). A charge puts an item on a ticket (or on the client, for prepaid hours
//! sold): the price is copied onto it, so changing the item later never changes a charge.
//!
//! The rules, each tested below:
//! - Labour items are priced per hour and their quantity is minutes; fixed items per unit.
//!   Amounts round to the cent half away from zero (`hourly_amount`).
//! - Who pays for a labour charge is decided when it is made (`decide_charge`): an item that
//!   draws prepaid hours takes them first (#32, the rest is billed); else, when the item lets a
//!   contract cover it and an hourly contract line covers that work, the contract bills the time;
//!   else the charge bills at the item's price. "No charge" is always possible.
//! - A ticket's billing status (`ticket_billing_status`): time nothing will bill comes first
//!   (Not charged), then charges waiting for an invoice (Pending), on a draft (On draft), all on
//!   finalized invoices (Invoiced), work covered by a contract or prepaid hours (Covered), else
//!   Non-billable.

use crate::billing::*;
use crate::{Id, Ts};
use serde::{Deserialize, Serialize};

/// What a charge item is, for grouping and reports (Syncro's categories).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChargeCategory {
    Labor,
    PrepayHours,
    Saas,
    Hardware,
    Deposit,
    Other,
}

impl ChargeCategory {
    pub const ALL: [ChargeCategory; 6] =
        [ChargeCategory::Labor, ChargeCategory::PrepayHours, ChargeCategory::Saas, ChargeCategory::Hardware, ChargeCategory::Deposit, ChargeCategory::Other];
    pub fn key(self) -> &'static str {
        match self {
            ChargeCategory::Labor => "labor",
            ChargeCategory::PrepayHours => "prepay_hours",
            ChargeCategory::Saas => "saas",
            ChargeCategory::Hardware => "hardware",
            ChargeCategory::Deposit => "deposit",
            ChargeCategory::Other => "other",
        }
    }
    pub fn from_key(s: &str) -> Option<ChargeCategory> {
        ChargeCategory::ALL.into_iter().find(|x| x.key() == s)
    }
    pub fn label(self) -> &'static str {
        match self {
            ChargeCategory::Labor => "Labour",
            ChargeCategory::PrepayHours => "Prepaid hours",
            ChargeCategory::Saas => "SaaS",
            ChargeCategory::Hardware => "Hardware",
            ChargeCategory::Deposit => "Deposit",
            ChargeCategory::Other => "Other",
        }
    }
}

/// How a charge item is counted: by the hour (quantity in minutes) or by the unit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChargeUnit {
    Hour,
    Each,
}

impl ChargeUnit {
    pub fn key(self) -> &'static str {
        match self {
            ChargeUnit::Hour => "hour",
            ChargeUnit::Each => "each",
        }
    }
    pub fn from_key(s: &str) -> Option<ChargeUnit> {
        [ChargeUnit::Hour, ChargeUnit::Each].into_iter().find(|x| x.key() == s)
    }
    pub fn label(self) -> &'static str {
        match self {
            ChargeUnit::Hour => "Per hour",
            ChargeUnit::Each => "Each",
        }
    }
}

/// An item in the charge catalog.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChargeItem {
    pub id: Id,
    pub name: String,
    pub category: ChargeCategory,
    pub unit: ChargeUnit,
    /// What it costs us, per hour or unit.
    pub cost: Cents,
    /// What the client pays, per hour or unit.
    pub price: Cents,
    pub taxable: bool,
    /// Labour a client's contract may cover (Labor yes; Rush labor no: always billed).
    pub contract_covers: bool,
    /// Draws the client's prepaid hours first (Contract labor, #32).
    pub draws_prepaid: bool,
    pub retired: bool,
}

pub fn validate_charge_item(i: &ChargeItem) -> Result<(), String> {
    crate::validate_name("charge item", &i.name)?;
    for (what, v) in [("cost", i.cost), ("price", i.price)] {
        if !(0..=MONEY_MAX).contains(&v) {
            return Err(format!("Keep the {what} between $0.00 and {}.", fmt_money(MONEY_MAX)));
        }
    }
    if i.unit == ChargeUnit::Each && (i.contract_covers || i.draws_prepaid) {
        return Err("Only hourly items can be covered by a contract or draw prepaid hours.".into());
    }
    if i.category == ChargeCategory::PrepayHours && i.unit != ChargeUnit::Hour {
        return Err("Prepaid hours are sold by the hour.".into());
    }
    if i.category == ChargeCategory::PrepayHours && (i.contract_covers || i.draws_prepaid) {
        return Err("Prepaid hours sold are billed, never covered or drawn from prepaid hours.".into());
    }
    Ok(())
}

/// The margin as a whole percent of the price, rounded half away from zero; None when the
/// price is zero.
pub fn margin_percent(cost: Cents, price: Cents) -> Option<i64> {
    if price <= 0 {
        return None;
    }
    Some(round_div((price - cost) as i128 * 100, price as i128))
}

/// "$125.00 / hour", "$85.00 each".
pub fn fmt_item_price(price: Cents, unit: ChargeUnit) -> String {
    match unit {
        ChargeUnit::Hour => format!("{} / hour", fmt_money(price)),
        ChargeUnit::Each => format!("{} each", fmt_money(price)),
    }
}

/// The money for a quantity of an item: minutes at the hourly price, or units at the unit price.
pub fn charge_amount(unit: ChargeUnit, quantity: i64, price: Cents) -> Cents {
    match unit {
        ChargeUnit::Hour => hourly_amount(quantity, price),
        ChargeUnit::Each => price * quantity,
    }
}

/// "1.50 h", "2".
pub fn fmt_quantity(unit: ChargeUnit, quantity: i64) -> String {
    match unit {
        ChargeUnit::Hour => format!("{} h", crate::fmt_hours(quantity)),
        ChargeUnit::Each => quantity.to_string(),
    }
}

/// Who pays for a charge.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChargeBilling {
    /// Billed by itself at the item's price (on an invoice once).
    Billable,
    /// The client's contract bills the time (its hourly line), not this charge.
    Contract,
    /// Drawn from the client's prepaid hours (#32).
    Prepaid,
    /// Recorded, deliberately not billed.
    NoCharge,
}

impl ChargeBilling {
    pub const ALL: [ChargeBilling; 4] = [ChargeBilling::Billable, ChargeBilling::Contract, ChargeBilling::Prepaid, ChargeBilling::NoCharge];
    pub fn key(self) -> &'static str {
        match self {
            ChargeBilling::Billable => "billable",
            ChargeBilling::Contract => "contract",
            ChargeBilling::Prepaid => "prepaid",
            ChargeBilling::NoCharge => "no_charge",
        }
    }
    pub fn from_key(s: &str) -> Option<ChargeBilling> {
        ChargeBilling::ALL.into_iter().find(|x| x.key() == s)
    }
    pub fn label(self) -> &'static str {
        match self {
            ChargeBilling::Billable => "Billable",
            ChargeBilling::Contract => "Covered by contract",
            ChargeBilling::Prepaid => "Prepaid hours",
            ChargeBilling::NoCharge => "No charge",
        }
    }
}

/// What a new charge bills.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChargeDecision {
    pub billing: ChargeBilling,
    /// Minutes drawn from prepaid hours (0 unless the item draws them).
    pub prepaid_minutes: i64,
    /// What the charge itself bills: 0 when a contract, prepaid hours or no charge take it all.
    pub amount: Cents,
}

/// Decides who pays for `quantity` of `item` (minutes for hourly items). `contract_line` is
/// whether an hourly contract line covers this work; `prepaid_left` the client's prepaid minutes
/// left (0 when none); `no_charge` the person said not to bill it.
pub fn decide_charge(item: &ChargeItem, quantity: i64, price: Cents, contract_line: bool, prepaid_left: i64, no_charge: bool) -> ChargeDecision {
    if no_charge {
        return ChargeDecision { billing: ChargeBilling::NoCharge, prepaid_minutes: 0, amount: 0 };
    }
    if item.unit == ChargeUnit::Hour && item.draws_prepaid && prepaid_left > 0 {
        let drawn = quantity.min(prepaid_left);
        let rest = quantity - drawn;
        return if rest == 0 {
            ChargeDecision { billing: ChargeBilling::Prepaid, prepaid_minutes: drawn, amount: 0 }
        } else {
            // Prepaid hours ran out part way: the rest is billed at the item's price.
            ChargeDecision { billing: ChargeBilling::Billable, prepaid_minutes: drawn, amount: charge_amount(item.unit, rest, price) }
        };
    }
    if item.unit == ChargeUnit::Hour && item.contract_covers && contract_line {
        return ChargeDecision { billing: ChargeBilling::Contract, prepaid_minutes: 0, amount: 0 };
    }
    ChargeDecision { billing: ChargeBilling::Billable, prepaid_minutes: 0, amount: charge_amount(item.unit, quantity, price) }
}

pub fn validate_charge_quantity(unit: ChargeUnit, quantity: i64) -> Result<(), String> {
    match unit {
        ChargeUnit::Hour if !(1..=24 * 60).contains(&quantity) => Err("Enter between 1 minute and 24 hours.".into()),
        ChargeUnit::Each if !(1..=QUANTITY_MAX).contains(&quantity) => Err(format!("Enter a quantity from 1 to {QUANTITY_MAX}.")),
        _ => Ok(()),
    }
}

/// A ticket's billing at a glance (the queue column and the ticket page).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BillingStatus {
    /// Billable time that no charge, contract or prepaid hours will bill.
    NotCharged,
    /// Billable charges not on any invoice yet.
    Pending,
    /// Billable charges on a draft invoice, none waiting.
    OnDraft,
    /// Every billable charge is on a finalized invoice.
    Invoiced,
    /// Work covered by a contract or prepaid hours, nothing billed by itself.
    Covered,
    NonBillable,
}

impl BillingStatus {
    pub fn label(self) -> &'static str {
        match self {
            BillingStatus::NotCharged => "Not charged",
            BillingStatus::Pending => "Pending",
            BillingStatus::OnDraft => "On draft",
            BillingStatus::Invoiced => "Invoiced",
            BillingStatus::Covered => "Covered",
            BillingStatus::NonBillable => "Non-billable",
        }
    }
}

/// What the status is worked out from, for one ticket.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TicketChargeCounts {
    /// Billable time entries that nothing will bill (see `UNCHARGED_WINDOW_DAYS`).
    pub uncharged_entries: i64,
    pub pending: i64,
    pub on_draft: i64,
    pub invoiced: i64,
    /// Charges a contract or prepaid hours took, and time a contract line bills.
    pub covered: i64,
}

/// Where a billing status sorts (#66): time not charged first, non-billable last.
pub fn billing_rank(b: BillingStatus) -> i64 {
    match b {
        BillingStatus::NotCharged => 0,
        BillingStatus::Pending => 1,
        BillingStatus::OnDraft => 2,
        BillingStatus::Invoiced => 3,
        BillingStatus::Covered => 4,
        BillingStatus::NonBillable => 5,
    }
}

pub fn ticket_billing_status(c: &TicketChargeCounts) -> BillingStatus {
    if c.uncharged_entries > 0 {
        BillingStatus::NotCharged
    } else if c.pending > 0 {
        BillingStatus::Pending
    } else if c.on_draft > 0 {
        BillingStatus::OnDraft
    } else if c.invoiced > 0 {
        BillingStatus::Invoiced
    } else if c.covered > 0 {
        BillingStatus::Covered
    } else {
        BillingStatus::NonBillable
    }
}

/// Time older than this is not warned about: work from before charges were kept is taken as
/// settled. 90 days covers a quarterly billing cycle.
pub const UNCHARGED_WINDOW_DAYS: i64 = 90;

/// The earliest start time the uncharged-time warning looks at.
pub fn uncharged_since(now: Ts) -> Ts {
    now - UNCHARGED_WINDOW_DAYS * 86_400
}

/// A charge as stored.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Charge {
    pub id: Id,
    pub client_id: Id,
    pub ticket_id: Option<Id>,
    pub item_id: Id,
    pub description: String,
    pub time_entry_id: Option<Id>,
    /// Minutes for hourly items, units for the rest.
    pub quantity: i64,
    pub unit: ChargeUnit,
    pub unit_price: Cents,
    pub unit_cost: Cents,
    pub billing: ChargeBilling,
    pub prepaid_minutes: i64,
    pub amount: Cents,
    pub taxable: bool,
    /// "2026-12-14", the day of the work (billing time zone).
    pub on: String,
    pub created_by: Option<Id>,
    pub created_at: Ts,
    /// On an invoice: its number (finalized) or "draft".
    pub invoice_id: Option<Id>,
    pub invoice_finalized: bool,
}

/// The invoice line for a billable charge (#51): labour as hours at the hourly price (only the
/// minutes not taken from prepaid hours), the rest as a count at the unit price. `label` names
/// the ticket ("T-000123 Printer jam"); tax per line, half away from zero.
pub fn charge_line(c: &Charge, label: &str, tax_rate: Option<i64>) -> Result<crate::invoice::InvoiceLine, String> {
    use crate::invoice::{InvoiceLine, InvoiceLineKind};
    if c.billing != ChargeBilling::Billable || c.amount <= 0 {
        return Err("Only a charge that bills can go on an invoice.".into());
    }
    let mut description = if label.trim().is_empty() { c.description.clone() } else { format!("{}: {}", label.trim(), c.description) };
    if description.chars().count() > DESCRIPTION_MAX {
        description = description.chars().take(DESCRIPTION_MAX - 1).collect::<String>() + "…";
    }
    let (kind, quantity) = match c.unit {
        ChargeUnit::Hour => (InvoiceLineKind::Hourly, c.quantity - c.prepaid_minutes),
        ChargeUnit::Each => (InvoiceLineKind::Manual, c.quantity),
    };
    Ok(InvoiceLine {
        id: 0,
        kind,
        description,
        contract_line_id: None,
        quantity,
        unit_price: c.unit_price,
        amount: c.amount,
        taxable: c.taxable,
        tax: line_tax(c.amount, c.taxable, tax_rate),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(unit: ChargeUnit, price: Cents) -> ChargeItem {
        ChargeItem { id: 1, name: "Labor".into(), category: ChargeCategory::Labor, unit, cost: 4_000, price, taxable: false, contract_covers: unit == ChargeUnit::Hour, draws_prepaid: false, retired: false }
    }

    #[test]
    fn items_need_a_name_sane_money_and_matching_flags() {
        let ok = item(ChargeUnit::Hour, 12_500);
        assert!(validate_charge_item(&ok).is_ok());
        assert!(validate_charge_item(&ChargeItem { name: " ".into(), ..ok.clone() }).unwrap_err().contains("Give the charge item a name"));
        assert!(validate_charge_item(&ChargeItem { cost: -1, ..ok.clone() }).unwrap_err().contains("cost"));
        assert!(validate_charge_item(&ChargeItem { price: MONEY_MAX + 1, ..ok.clone() }).unwrap_err().contains("price"));
        let trip = ChargeItem { unit: ChargeUnit::Each, contract_covers: false, ..ok.clone() };
        assert!(validate_charge_item(&trip).is_ok());
        assert!(validate_charge_item(&ChargeItem { contract_covers: true, ..trip.clone() }).unwrap_err().contains("Only hourly items"));
        let prepay = ChargeItem { category: ChargeCategory::PrepayHours, contract_covers: false, ..ok.clone() };
        assert!(validate_charge_item(&prepay).is_ok());
        assert!(validate_charge_item(&ChargeItem { unit: ChargeUnit::Each, ..prepay.clone() }).unwrap_err().contains("by the hour"));
        assert!(validate_charge_item(&ChargeItem { draws_prepaid: true, ..prepay }).unwrap_err().contains("never covered"));
        for c in ChargeCategory::ALL {
            assert_eq!(ChargeCategory::from_key(c.key()), Some(c));
        }
        for b in ChargeBilling::ALL {
            assert_eq!(ChargeBilling::from_key(b.key()), Some(b));
        }
    }

    #[test]
    fn margin_and_amounts_round_half_away_from_zero() {
        assert_eq!(margin_percent(4_000, 12_500), Some(68), "68% margin");
        assert_eq!(margin_percent(0, 8_500), Some(100));
        assert_eq!(margin_percent(9_000, 8_500), Some(-6), "sold below cost: -5.88% -> -6");
        assert_eq!(margin_percent(1, 0), None);
        assert_eq!(charge_amount(ChargeUnit::Hour, 90, 12_500), 18_750);
        assert_eq!(charge_amount(ChargeUnit::Hour, 7, 12_500), 1_458, "7/60 of $125 = $14.5833");
        assert_eq!(charge_amount(ChargeUnit::Hour, 1, 30), 1, "half a cent rounds up");
        assert_eq!(charge_amount(ChargeUnit::Each, 3, 8_500), 25_500);
        assert_eq!(fmt_item_price(8_500, ChargeUnit::Each), "$85.00 each");
        assert_eq!(fmt_item_price(12_500, ChargeUnit::Hour), "$125.00 / hour");
        assert_eq!(fmt_quantity(ChargeUnit::Hour, 90), "1.50 h");
        assert_eq!(fmt_quantity(ChargeUnit::Each, 2), "2");
    }

    #[test]
    fn who_pays_prepaid_first_then_contract_then_billed() {
        let labor = item(ChargeUnit::Hour, 12_500);
        let rush = ChargeItem { contract_covers: false, price: 18_750, ..labor.clone() };
        let contract_labor = ChargeItem { draws_prepaid: true, ..labor.clone() };
        let trip = ChargeItem { unit: ChargeUnit::Each, contract_covers: false, ..labor.clone() };
        // A contract line covers Labor, never Rush labor.
        assert_eq!(decide_charge(&labor, 60, 12_500, true, 0, false), ChargeDecision { billing: ChargeBilling::Contract, prepaid_minutes: 0, amount: 0 });
        assert_eq!(decide_charge(&labor, 60, 12_500, false, 0, false), ChargeDecision { billing: ChargeBilling::Billable, prepaid_minutes: 0, amount: 12_500 });
        assert_eq!(decide_charge(&rush, 60, 18_750, true, 0, false).billing, ChargeBilling::Billable);
        // Contract labour draws prepaid hours first; what is left over is billed.
        assert_eq!(decide_charge(&contract_labor, 45, 12_500, true, 120, false), ChargeDecision { billing: ChargeBilling::Prepaid, prepaid_minutes: 45, amount: 0 });
        assert_eq!(decide_charge(&contract_labor, 90, 12_500, false, 30, false), ChargeDecision { billing: ChargeBilling::Billable, prepaid_minutes: 30, amount: 12_500 }, "60 of 90 min billed");
        assert_eq!(decide_charge(&contract_labor, 90, 12_500, true, 0, false).billing, ChargeBilling::Contract, "no hours left: the contract covers it");
        // A fixed charge is billed; no charge is always possible.
        assert_eq!(decide_charge(&trip, 1, 8_500, true, 600, false), ChargeDecision { billing: ChargeBilling::Billable, prepaid_minutes: 0, amount: 8_500 });
        assert_eq!(decide_charge(&labor, 60, 12_500, false, 0, true), ChargeDecision { billing: ChargeBilling::NoCharge, prepaid_minutes: 0, amount: 0 });
        assert!(validate_charge_quantity(ChargeUnit::Hour, 0).is_err() && validate_charge_quantity(ChargeUnit::Hour, 1441).is_err());
        assert!(validate_charge_quantity(ChargeUnit::Each, 2).is_ok());
    }

    #[test]
    fn billing_status_puts_uncharged_time_first() {
        let s = |u, p, d, i, c| ticket_billing_status(&TicketChargeCounts { uncharged_entries: u, pending: p, on_draft: d, invoiced: i, covered: c });
        assert_eq!(s(1, 1, 1, 1, 1), BillingStatus::NotCharged, "time nothing will bill is the warning");
        assert_eq!(s(0, 1, 1, 1, 1), BillingStatus::Pending);
        assert_eq!(s(0, 0, 1, 1, 0), BillingStatus::OnDraft);
        assert_eq!(s(0, 0, 0, 2, 1), BillingStatus::Invoiced);
        assert_eq!(s(0, 0, 0, 0, 3), BillingStatus::Covered);
        assert_eq!(s(0, 0, 0, 0, 0), BillingStatus::NonBillable);
        assert_eq!(BillingStatus::NotCharged.label(), "Not charged");
        assert_eq!(uncharged_since(100 * 86_400), 10 * 86_400);
    }

    #[test]
    fn a_charge_becomes_one_invoice_line() {
        let c = Charge {
            id: 1,
            client_id: 1,
            ticket_id: Some(1),
            item_id: 1,
            description: "Rush labor".into(),
            time_entry_id: None,
            quantity: 35,
            unit: ChargeUnit::Hour,
            unit_price: 18_750,
            unit_cost: 4_500,
            billing: ChargeBilling::Billable,
            prepaid_minutes: 0,
            amount: 10_938,
            taxable: false,
            on: "2026-12-14".into(),
            created_by: None,
            created_at: 0,
            invoice_id: None,
            invoice_finalized: false,
        };
        let l = charge_line(&c, "T-000123 Printer", Some(88_750)).unwrap();
        assert_eq!((l.kind, l.quantity, l.unit_price, l.amount, l.tax), (crate::invoice::InvoiceLineKind::Hourly, 35, 18_750, 10_938, 0));
        assert_eq!(l.description, "T-000123 Printer: Rush labor");
        let trip = Charge { unit: ChargeUnit::Each, quantity: 2, unit_price: 8_500, amount: 17_000, taxable: true, description: "Trip charge".into(), ..c.clone() };
        let l = charge_line(&trip, "", Some(88_750)).unwrap();
        assert_eq!((l.kind, l.quantity, l.amount, l.tax), (crate::invoice::InvoiceLineKind::Manual, 2, 17_000, 1_509), "$170 x 8.875% = $15.0875 -> $15.09");
        let part = Charge { prepaid_minutes: 20, amount: 2_813, unit_price: 11_250, ..c.clone() };
        assert_eq!(charge_line(&part, "x", None).unwrap().quantity, 15, "only the minutes not prepaid");
        assert!(charge_line(&Charge { billing: ChargeBilling::Contract, amount: 0, ..c.clone() }, "x", None).unwrap_err().contains("Only a charge that bills"));
        let long = charge_line(&c, &"x".repeat(300), None).unwrap();
        assert_eq!(long.description.chars().count(), DESCRIPTION_MAX);
    }
}
