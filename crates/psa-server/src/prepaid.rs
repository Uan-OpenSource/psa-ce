//! Prepaid hour blocks (#32): the client's balance, alert and statement.

use super::*;

#[derive(Serialize)]
pub(crate) struct StatementRowView {
    /// "December 2026".
    month: String,
    bought: String,
    used: String,
    balance: String,
}

#[derive(Serialize)]
pub(crate) struct PrepaidView {
    minutes_left: i64,
    /// "7h 05m left".
    balance: String,
    alert: Option<PrepaidAlert>,
    /// The alert as a sentence, or empty.
    alert_text: String,
    statement: Vec<StatementRowView>,
}

const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];

fn month_label(m: &str) -> String {
    match (m.get(..4), m.get(5..7).and_then(|x| x.parse::<usize>().ok())) {
        (Some(y), Some(mo)) if (1..=12).contains(&mo) => format!("{} {y}", MONTHS[mo - 1]),
        _ => m.to_string(),
    }
}

pub(crate) fn prepaid_view(d: &Desk, client_id: Id) -> R<Option<PrepaidView>> {
    Ok(d.prepaid_summary(client_id)?.map(|(left, statement, alert)| PrepaidView {
        minutes_left: left,
        balance: format!("{} left", fmt_minutes(left)),
        alert,
        alert_text: alert.map(|a| prepaid_alert_text(a, left)).unwrap_or_default(),
        statement: statement
            .iter()
            .rev()
            .map(|r| StatementRowView { month: month_label(&r.month), bought: fmt_minutes(r.bought), used: fmt_minutes(r.used), balance: fmt_minutes(r.balance) })
            .collect(),
    }))
}

pub(crate) fn prepaid(s: &Ctx, client_id: Id) -> R<Option<PrepaidView>> {
    let d = s.desk()?;
    d.client(client_id)?;
    prepaid_view(&d, client_id)
}

/// Sells the client a block of prepaid hours: a charge of the Prepay hours item, billed on the
/// next invoice. `hours` as typed ("10", "7.5").
pub(crate) fn sell_prepaid(s: &Ctx, client_id: Id, hours: String) -> R<String> {
    let by = s.me()?;
    let h: f64 = hours.trim().parse().map_err(|_| format!("{} is not a number of hours.", hours.trim()))?;
    let minutes = (h * 60.0).round() as i64;
    if !(1..=1_000 * 60).contains(&minutes) {
        return Err("Sell between 1 minute and 1,000 hours.".into());
    }
    let mut d = s.desk()?;
    let item = d
        .charge_items()?
        .into_iter()
        .find(|i| i.category == ChargeCategory::PrepayHours && !i.retired)
        .ok_or("There is no Prepay hours charge item. Add one in Settings > Charge items first.")?;
    d.add_charge(&psa_store::NewCharge { client_id: Some(client_id), item_id: item.id, quantity: Some(minutes), description: format!("{} ({})", item.name, fmt_minutes(minutes)), ..Default::default() }, by, now())?;
    Ok(format!("Sold {} of prepaid hours; the charge waits for the next invoice.", fmt_minutes(minutes)))
}
