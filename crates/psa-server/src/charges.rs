//! Charge items and charges (#50): thin wrappers over the desk. Amounts cross as cents and as the
//! core's own text; typed money and quantities are read by the core.

use super::*;
use psa_store::NewCharge;

#[derive(Serialize)]
pub(crate) struct ChargeItemView {
    item: ChargeItem,
    category_label: &'static str,
    unit_label: &'static str,
    /// "$125.00 / hour", "$85.00 each".
    price_text: String,
    price_input: String,
    cost_input: String,
    /// "68%", or empty when the price is zero.
    margin: String,
}

fn item_view(i: ChargeItem) -> ChargeItemView {
    ChargeItemView {
        category_label: i.category.label(),
        unit_label: i.unit.label(),
        price_text: fmt_item_price(i.price, i.unit),
        price_input: money_input(i.price),
        cost_input: money_input(i.cost),
        margin: margin_percent(i.cost, i.price).map(|m| format!("{m}%")).unwrap_or_default(),
        item: i,
    }
}

#[derive(Serialize)]
pub(crate) struct ChargeCatalog {
    items: Vec<ChargeItemView>,
    categories: Vec<Choice<ChargeCategory>>,
}

pub(crate) fn charge_items(s: &Ctx) -> R<ChargeCatalog> {
    Ok(ChargeCatalog {
        items: s.desk()?.charge_items()?.into_iter().map(item_view).collect(),
        categories: ChargeCategory::ALL.iter().map(|c| Choice { key: *c, label: c.label() }).collect(),
    })
}

/// A charge item as the Settings form sends it: money as typed.
#[derive(Deserialize)]
pub(crate) struct ChargeItemForm {
    id: Option<Id>,
    name: String,
    category: ChargeCategory,
    unit: ChargeUnit,
    cost: String,
    price: String,
    taxable: bool,
    contract_covers: bool,
    draws_prepaid: bool,
}

pub(crate) fn save_charge_item(s: &Ctx, form: ChargeItemForm) -> R<Id> {
    validate_name("charge item", &form.name)?;
    let cost = parse_money(&form.cost).map_err(|x| format!("Cost: {x}"))?;
    let price = parse_money(&form.price).map_err(|x| format!("Price: {x}"))?;
    let item = ChargeItem {
        id: form.id.unwrap_or(0),
        name: form.name,
        category: form.category,
        unit: form.unit,
        cost,
        price,
        taxable: form.taxable,
        contract_covers: form.contract_covers,
        draws_prepaid: form.draws_prepaid,
        retired: false,
    };
    s.require_save(form.id)?;
    let d = s.desk()?;
    match form.id {
        Some(id) => d.update_charge_item(&item).map(|_| id),
        None => d.add_charge_item(&item),
    }
}

pub(crate) fn set_charge_item_retired(s: &Ctx, id: Id, retired: bool) -> R<()> {
    s.desk()?.set_charge_item_retired(id, retired)
}

/// A charge on the ticket screen.
#[derive(Serialize)]
pub(crate) struct ChargeView {
    charge: Charge,
    item_name: String,
    /// "1.50 h", "2".
    quantity: String,
    /// "$187.50", or "Covered by contract" and the like when nothing is billed.
    amount_text: String,
    billing_label: &'static str,
    /// "Pending", "On draft", "Invoiced", or empty when not billed.
    invoice_state: &'static str,
    /// "45m from prepaid hours", or empty.
    note: String,
    by: String,
}

pub(crate) fn charge_view(d: &Desk, c: Charge, items: &[ChargeItem]) -> ChargeView {
    let invoice_state = match (c.billing, c.invoice_id, c.invoice_finalized) {
        (ChargeBilling::Billable, None, _) => "Pending",
        (ChargeBilling::Billable, Some(_), false) => "On draft",
        (ChargeBilling::Billable, Some(_), true) => "Invoiced",
        _ => "",
    };
    ChargeView {
        item_name: items.iter().find(|i| i.id == c.item_id).map(|i| i.name.clone()).unwrap_or_default(),
        quantity: fmt_quantity(c.unit, c.quantity),
        amount_text: if c.billing == ChargeBilling::Billable { fmt_money(c.amount) } else { c.billing.label().to_string() },
        billing_label: c.billing.label(),
        invoice_state,
        note: if c.prepaid_minutes > 0 { format!("{} from prepaid hours", fmt_minutes(c.prepaid_minutes)) } else { String::new() },
        by: c.created_by.and_then(|id| d.techs().ok()?.into_iter().find(|t| t.id == id).map(|t| t.name)).unwrap_or_default(),
        charge: c,
    }
}

/// A charge as the ticket screen sends it.
#[derive(Deserialize)]
pub(crate) struct ChargeForm {
    item_id: Id,
    /// Minutes (hourly items) or a count, as typed; empty takes the time entry's minutes.
    quantity: String,
    time_entry_id: Option<Id>,
    description: String,
    no_charge: bool,
}

/// Reads the quantity box: a whole number, or empty (the time entry's minutes).
pub(crate) fn read_quantity(text: &str) -> R<Option<i64>> {
    let t = text.trim();
    if t.is_empty() {
        return Ok(None);
    }
    t.parse::<i64>().map(Some).map_err(|_| format!("{t} is not a whole number. Enter minutes for labour or a count for the rest."))
}

pub(crate) fn add_charge(s: &Ctx, ticket_id: Id, form: ChargeForm) -> R<Id> {
    let by = s.me()?;
    let quantity = read_quantity(&form.quantity)?;
    let mut d = s.desk()?;
    d.add_charge(
        &NewCharge { ticket_id: Some(ticket_id), client_id: None, item_id: form.item_id, quantity, time_entry_id: form.time_entry_id, description: form.description, no_charge: form.no_charge, top_up: false, price: None },
        by,
        now(),
    )
}

pub(crate) fn remove_charge(s: &Ctx, charge_id: Id) -> R<()> {
    let by = s.me()?;
    s.desk()?.remove_charge(charge_id, by, now())
}

/// Charges every piece of uncharged time on the ticket with one labour item; returns how many.
pub(crate) fn charge_uncharged(s: &Ctx, ticket_id: Id, item_id: Id) -> R<usize> {
    let by = s.me()?;
    let mut d = s.desk()?;
    let t = now();
    let entries = d.uncharged_time(t)?.remove(&ticket_id).unwrap_or_default();
    if entries.is_empty() {
        return Err("There is no uncharged time on this ticket.".into());
    }
    for (entry, _) in &entries {
        d.add_charge(&NewCharge { ticket_id: Some(ticket_id), item_id, time_entry_id: Some(*entry), ..Default::default() }, by, t)?;
    }
    Ok(entries.len())
}
