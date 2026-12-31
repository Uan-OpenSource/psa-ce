//! Recurring invoice runs (#52): the plan on the client page and its run history. The runs
//! themselves are the server's schedule (`Server::tick`), never a desktop's.

use super::*;

impl Server {
    /// Recurring runs whose period has started (made up once when the server was off).
    pub fn run_due(&self, now: Ts) -> usize {
        let made = lk(&self.desk).run_recurring_due(now).map(|v| v.len()).unwrap_or(0);
        if made > 0 {
            self.publish("");
        }
        made
    }
}

#[derive(Serialize)]
pub(crate) struct RunView {
    run: RecurringRun,
    /// "Dec 1 – Dec 31, 2026".
    period: String,
    ran: String,
    outcome_label: &'static str,
    invoice: String,
    total: String,
    /// "Paid", "Open $120.00", "Draft", or empty.
    paid: String,
}

#[derive(Serialize)]
pub(crate) struct RecurringView {
    plan: RecurringPlan,
    /// False until the plan is saved once.
    saved: bool,
    runs: Vec<RunView>,
    /// The status rows a plan can take charges from (#77), in order.
    statuses: Vec<RowChoice>,
}

pub(crate) fn recurring_plan(s: &Ctx, client_id: Id) -> R<RecurringView> {
    let d = s.desk()?;
    d.client(client_id)?;
    let t = now();
    let saved = d.recurring_plan(client_id)?;
    let plan = match &saved {
        Some(p) => p.clone(),
        None => {
            let schedule = d.billing_schedule(client_id)?;
            RecurringPlan::new(client_id, &date_text(period_containing(&schedule, d.today(t)?).start))
        }
    };
    let runs = d
        .recurring_runs(client_id)?
        .into_iter()
        .map(|r| {
            let sum = r.invoice_id.and_then(|i| d.invoice_summary(i).ok());
            let (invoice, total, paid) = match &sum {
                Some(x) if x.state == InvoiceState::Finalized => (
                    x.number.clone().unwrap_or_default(),
                    fmt_money(x.total),
                    if x.owed() == 0 { "Paid".to_string() } else { format!("Open {}", fmt_money(x.owed())) },
                ),
                Some(x) => ("Draft".into(), fmt_money(x.total), "Draft".into()),
                None => (String::new(), String::new(), String::new()),
            };
            let period = match (parse_date(&r.period_start), parse_date(&r.period_end)) {
                (Ok(a), Ok(b)) => format!("{} – {}", fmt_date_short(a), fmt_date_short(b)),
                _ => r.period_start.clone(),
            };
            RunView {
                ran: short_local(r.ran_at, t),
                outcome_label: match r.outcome {
                    RunOutcome::Made => "Invoice made",
                    RunOutcome::Existing => "Already invoiced",
                    RunOutcome::Nothing => "Nothing to bill",
                    RunOutcome::Failed => "Failed",
                },
                period,
                invoice,
                total,
                paid,
                run: r,
            }
        })
        .collect();
    Ok(RecurringView {
        plan,
        saved: saved.is_some(),
        runs,
        statuses: d.status_defs()?.into_iter().filter(|s| s.id != Status::New.builtin_id() && !s.retired).map(|s| RowChoice { key: s.id, label: s.name, colour: s.colour }).collect(),
    })
}

pub(crate) fn save_recurring_plan(s: &Ctx, plan: RecurringPlan) -> R<()> {
    s.desk()?.save_recurring_plan(&plan)
}
