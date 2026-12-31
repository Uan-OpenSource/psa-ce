//! Usage counts (#31): the per-unit lines of a client's contracts and the count each month
//! bills, entered by hand for now.

use super::*;

#[derive(Serialize)]
pub(crate) struct UsageCountView {
    count: UsageCount,
    /// "December 2026".
    month_text: String,
    source_label: &'static str,
    /// Who entered it ("Jamie Tech"), empty for counts the app made.
    by: String,
    /// "Dec 14 10:38".
    when: String,
}

#[derive(Serialize)]
pub(crate) struct UsageLineView {
    line_id: Id,
    contract: String,
    /// The line's description ("Microsoft 365 Business Standard").
    description: String,
    /// "$12.50 / unit / month".
    rate_text: String,
    /// The count this month bills, if any.
    this_month: Option<i64>,
    this_month_text: String,
    /// The first month a new count can be for ("2026-12"): this month, or the month after the
    /// last one billed.
    next_month: String,
    /// "Billed up to November 2026", or empty.
    billed_to: String,
    /// Newest first.
    counts: Vec<UsageCountView>,
}

pub(crate) fn client_usage(s: &Ctx, client_id: Id) -> R<Vec<UsageLineView>> {
    let d = s.desk()?;
    let t = now();
    let today = d.today(t)?;
    let month = usage_month(today);
    let names: HashMap<Id, String> = d.techs()?.into_iter().map(|x| (x.id, x.name)).collect();
    Ok(d.usage_lines(client_id, today)?
        .into_iter()
        .map(|u| {
            let this = units_for_month(&u.counts, &month);
            let next = match &u.last_billed {
                Some(b) if *b >= month => psa_store::psa_core::next_month(b),
                _ => month.clone(),
            };
            UsageLineView {
                line_id: u.line.id,
                contract: u.contract,
                description: u.line.description.clone(),
                rate_text: format!("{} / unit / month", fmt_money(u.line.rate)),
                this_month_text: match this {
                    Some(n) => format!("{n} in {}", fmt_usage_month(&month)),
                    None => format!("No count for {} yet", fmt_usage_month(&month)),
                },
                this_month: this,
                next_month: next,
                billed_to: u.last_billed.as_deref().map(|b| format!("Billed up to {}", fmt_usage_month(b))).unwrap_or_default(),
                counts: u
                    .counts
                    .into_iter()
                    .rev()
                    .map(|c| UsageCountView {
                        month_text: fmt_usage_month(&c.month),
                        source_label: c.source.label(),
                        by: c.entered_by.and_then(|b| names.get(&b).cloned()).unwrap_or_default(),
                        when: if c.entered_at > 0 { short_local(c.entered_at, t) } else { String::new() },
                        count: c,
                    })
                    .collect(),
            }
        })
        .collect())
}

/// Records a count typed on the client page.
pub(crate) fn record_usage(s: &Ctx, line_id: Id, month: String, units: String, note: String) -> R<String> {
    let n: i64 = units.trim().replace(',', "").parse().map_err(|_| "Enter the count as a whole number from 0 to 100000.".to_string())?;
    let by = s.me()?;
    let mut d = s.desk()?;
    d.record_usage(line_id, &month, n, &note, UsageSource::Hand, by, now())?;
    let m = parse_usage_month(&month)?;
    Ok(format!("Recorded {n} from {}. It bills from that month until a later count.", fmt_usage_month(&m)))
}
