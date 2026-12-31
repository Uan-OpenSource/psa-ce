//! Products on contracts and invoices (#33). A product is a charge item sold by the unit
//! (hardware, a licence, a deposit) with a cost and a price; labour and prepaid hours are not
//! products. No stock and no purchase orders. Rules, each tested here or in the store:
//! - A product on a draft invoice is a billable charge for the client (price and cost copied)
//!   on its own line; taken off the draft it waits with the pending charges.
//! - A product on a contract bills quantity x monthly price for each month slice of a billing
//!   period the contract is active on, once per month (like fixed fees); its cost is copied
//!   when it is saved, so a catalog change never changes a contract product or an invoice line.
//! - Margin = price - cost, and its percent of the price.

use crate::billing::{fmt_money, line_tax, month_starts, BillingSchedule, Contract, Period, DESCRIPTION_MAX, MONEY_MAX, QUANTITY_MAX};
use crate::charges::{ChargeCategory, ChargeItem, ChargeUnit};
use crate::invoice::{InvoiceLine, InvoiceLineKind};
use crate::{Cents, Id};
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

/// Whether a catalog item is a product: sold by the unit and not prepaid hours.
pub fn is_product(i: &ChargeItem) -> bool {
    i.unit == ChargeUnit::Each && i.category != ChargeCategory::PrepayHours
}

/// A product billed every month on a contract.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ContractProduct {
    /// 0 for one not saved yet.
    pub id: Id,
    pub item_id: Id,
    /// Empty: the product's name.
    pub description: String,
    pub quantity: i64,
    /// A month, per unit.
    pub price: Cents,
    /// What one unit costs us, copied from the product when saved.
    pub unit_cost: Cents,
}

impl ContractProduct {
    pub fn monthly(&self) -> Cents {
        self.price * self.quantity
    }
    pub fn monthly_cost(&self) -> Cents {
        self.unit_cost * self.quantity
    }
}

/// A contract product's own rules. A new one (id 0) needs a product that is not retired.
pub fn validate_contract_product(p: &ContractProduct, items: &[ChargeItem], n: usize) -> Result<(), String> {
    let i = items.iter().find(|i| i.id == p.item_id).ok_or(format!("Product {n}: choose a product."))?;
    if !is_product(i) {
        return Err(format!("Product {n}: {} is charged by the hour; only items sold by the unit are products.", i.name));
    }
    if p.id == 0 && i.retired {
        return Err(format!("Product {n}: {} is retired. Choose another product.", i.name));
    }
    if !(1..=QUANTITY_MAX).contains(&p.quantity) {
        return Err(format!("Product {n}: the quantity is 1 to {QUANTITY_MAX}."));
    }
    if !(0..=MONEY_MAX).contains(&p.price) {
        return Err(format!("Product {n}: keep the price between $0.00 and {}.", fmt_money(MONEY_MAX)));
    }
    if p.description.chars().count() > DESCRIPTION_MAX {
        return Err(format!("Product {n}: keep the description under {DESCRIPTION_MAX} characters."));
    }
    Ok(())
}

/// A product line a draft will charge, with the months it bills and the unit cost behind it.
#[derive(Debug, Clone, PartialEq)]
pub struct DraftProductLine {
    pub line: InvoiceLine,
    pub months: Vec<NaiveDate>,
    pub product_id: Id,
    pub item_id: Id,
    pub unit_cost: Cents,
}

/// What a new draft charges for the contracts' products in `period` (the months each contract
/// is active on that `charged(product, month)` does not already cover).
pub fn draft_product_lines(
    contracts: &[(Contract, Vec<ContractProduct>)],
    schedule: &BillingSchedule,
    period: &Period,
    charged: &dyn Fn(Id, NaiveDate) -> bool,
    items: &[ChargeItem],
    tax_rate: Option<i64>,
) -> Vec<DraftProductLine> {
    let mut ordered: Vec<&(Contract, Vec<ContractProduct>)> = contracts.iter().collect();
    ordered.sort_by(|a, b| a.0.start_on.cmp(&b.0.start_on).then(a.0.id.cmp(&b.0.id)));
    let mut out = vec![];
    for (c, products) in ordered {
        for p in products {
            let months: Vec<NaiveDate> = month_starts(schedule, period).into_iter().filter(|m| c.active_on(*m) && !charged(p.id, *m)).collect();
            if months.is_empty() {
                continue;
            }
            let item = items.iter().find(|i| i.id == p.item_id);
            let taxable = item.is_some_and(|i| i.taxable);
            let quantity = p.quantity * months.len() as i64;
            let amount = p.price * quantity;
            let description = if p.description.trim().is_empty() { item.map(|i| i.name.clone()).unwrap_or_else(|| "Product".into()) } else { p.description.trim().to_string() };
            out.push(DraftProductLine {
                line: InvoiceLine {
                    id: 0,
                    kind: InvoiceLineKind::Fixed,
                    description,
                    contract_line_id: None,
                    quantity,
                    unit_price: p.price,
                    amount,
                    taxable,
                    tax: line_tax(amount, taxable, tax_rate),
                },
                months,
                product_id: p.id,
                item_id: p.item_id,
                unit_cost: p.unit_cost,
            });
        }
    }
    out
}

/// Price, cost and margin of some product lines.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ProductMargin {
    pub price: Cents,
    pub cost: Cents,
    pub margin: Cents,
    /// Whole percent of the price; None when the price is 0.
    pub percent: Option<i64>,
}

pub fn product_margin(price: Cents, cost: Cents) -> ProductMargin {
    ProductMargin { price, cost, margin: price - cost, percent: crate::charges::margin_percent(cost, price) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::billing::{parse_date, period_containing, Frequency, CURRENCY};

    fn item(id: Id, name: &str, unit: ChargeUnit, category: ChargeCategory, cost: Cents, price: Cents, retired: bool) -> ChargeItem {
        ChargeItem { id, name: name.into(), category, unit, cost, price, taxable: true, contract_covers: false, draws_prepaid: false, retired }
    }

    fn items() -> Vec<ChargeItem> {
        vec![
            item(1, "Firewall lease", ChargeUnit::Each, ChargeCategory::Hardware, 2_000, 3_500, false),
            item(2, "Labor", ChargeUnit::Hour, ChargeCategory::Labor, 5_000, 12_500, false),
            item(3, "Old switch", ChargeUnit::Each, ChargeCategory::Hardware, 1_000, 2_000, true),
            item(4, "Prepay", ChargeUnit::Hour, ChargeCategory::PrepayHours, 0, 10_000, false),
        ]
    }

    fn cp(id: Id, item_id: Id, qty: i64, price: Cents) -> ContractProduct {
        ContractProduct { id, item_id, description: String::new(), quantity: qty, price, unit_cost: 2_000 }
    }

    #[test]
    fn only_unit_items_are_products_and_a_new_one_needs_a_live_product() {
        let it = items();
        assert!(is_product(&it[0]) && !is_product(&it[1]) && !is_product(&it[3]));
        assert!(validate_contract_product(&cp(0, 1, 2, 3_500), &it, 1).is_ok());
        assert!(validate_contract_product(&cp(0, 2, 1, 1), &it, 1).unwrap_err().contains("by the hour"));
        assert!(validate_contract_product(&cp(0, 3, 1, 1), &it, 2).unwrap_err().contains("Product 2: Old switch is retired"));
        assert!(validate_contract_product(&cp(5, 3, 1, 1), &it, 1).is_ok(), "a saved one keeps its retired product");
        assert!(validate_contract_product(&cp(0, 9, 1, 1), &it, 1).unwrap_err().contains("choose a product"));
        assert!(validate_contract_product(&cp(0, 1, 0, 1), &it, 1).unwrap_err().contains("quantity is 1 to"));
        assert!(validate_contract_product(&cp(0, 1, 1, -1), &it, 1).unwrap_err().contains("keep the price"));
    }

    #[test]
    fn contract_products_bill_each_active_month_once_with_their_cost() {
        let q = BillingSchedule { frequency: Frequency::Quarterly, day: 1, anchor_month: 1 };
        let p = period_containing(&q, parse_date("2026-11-10").unwrap());
        let c = Contract { id: 1, client_id: 1, name: "Plan".into(), start_on: "2026-11-01".into(), end_on: None, currency: CURRENCY.into(), lines: vec![] };
        let list = vec![(c, vec![cp(7, 1, 2, 3_500)])];
        let none = |_: Id, _: NaiveDate| false;
        let l = draft_product_lines(&list, &q, &p, &none, &items(), Some(125_000));
        assert_eq!(l.len(), 1);
        assert_eq!((l[0].line.description.as_str(), l[0].line.quantity, l[0].line.unit_price, l[0].line.amount, l[0].line.tax), ("Firewall lease", 4, 3_500, 14_000, 1_750), "Nov and Dec, 2 units");
        assert_eq!((l[0].product_id, l[0].unit_cost, l[0].months.len()), (7, 2_000, 2));
        let nov = |id: Id, m: NaiveDate| id == 7 && m == parse_date("2026-11-01").unwrap();
        assert_eq!(draft_product_lines(&list, &q, &p, &nov, &items(), None)[0].line.quantity, 2);
        let all = |_: Id, _: NaiveDate| true;
        assert!(draft_product_lines(&list, &q, &p, &all, &items(), None).is_empty());
        let m = product_margin(14_000, 8_000);
        assert_eq!((m.margin, m.percent), (6_000, Some(43)));
        assert_eq!(product_margin(0, 100).percent, None);
    }
}
