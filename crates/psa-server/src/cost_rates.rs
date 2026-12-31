//! Cost rate per tech (#81), the server's commands. Only people with "See costs" may read them and
//! only with "Set cost rates" may change them; a Technician is refused both.

use super::*;

#[derive(Serialize)]
pub(crate) struct CostRatePerson {
    tech_id: Id,
    name: String,
    /// The rate today, "$45.00", or "No rate".
    current: String,
    /// Oldest first.
    rates: Vec<CostRate>,
}

#[derive(Serialize)]
pub(crate) struct CostRatesView {
    people: Vec<CostRatePerson>,
    /// Today in the billing time zone, for the screen's From box.
    today: String,
    can_set: bool,
}

pub(crate) fn cost_rates(s: &Ctx) -> R<CostRatesView> {
    let can_set = s.access()?.require(Permission::Do(Action::SetCostRates)).is_ok();
    let d = s.desk()?;
    let today = date_text(d.today(now())?);
    let all = d.cost_rates(None)?;
    let people = d
        .techs()?
        .into_iter()
        .map(|t| {
            let rates: Vec<CostRate> = all.iter().filter(|r| r.tech_id == t.id).cloned().collect();
            let book: Vec<(String, Cents)> = rates.iter().map(|r| (r.from.clone(), r.rate)).collect();
            let current = rate_on(&book, &today).map(fmt_money).unwrap_or_else(|| "No rate".into());
            CostRatePerson { tech_id: t.id, name: t.name, current, rates }
        })
        .collect();
    Ok(CostRatesView { people, today, can_set })
}

/// `rate` is typed dollars an hour ("45" or "45.50").
pub(crate) fn set_cost_rate(s: &Ctx, tech_id: Id, from: String, rate: String) -> R<Id> {
    let cents = parse_money(&rate).map_err(|x| format!("Cost rate: {x}"))?;
    let by = s.me()?;
    s.desk()?.set_cost_rate(tech_id, &from, cents, by, now())
}
