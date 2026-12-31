//! Contract renewals (#35): the server's beat opens each renewal ticket a month before (the only
//! place that does), and the list behind the dashboard's Renewals figure.

use super::*;

impl Server {
    /// Opens the renewal tickets due (30 days before each renewal date), once each.
    pub fn open_renewal_tickets(&self, now: Ts) -> usize {
        let n = lk(&self.desk).open_renewal_tickets_due(now).map(|v| v.len()).unwrap_or(0);
        if n > 0 {
            self.publish("");
        }
        n
    }
}

/// Contracts renewing, ending or due a review in the next 90 days (the list behind the figure).
pub(crate) fn dashboard_renewals(s: &Ctx) -> R<DashList> {
    let rows = s.desk()?.upcoming_renewals(now())?;
    let n = rows.len();
    Ok(DashList {
        title: "Renewals in the next 90 days".into(),
        columns: vec!["Client".into(), "Contract".into(), "Terms".into(), "Date".into(), "Notice by".into(), "Days left".into(), "Renewal ticket".into()],
        numeric: vec![false, false, false, false, false, true, false],
        rows: rows
            .iter()
            .map(|r| {
                let on = parse_date(&r.renewal_on).map(fmt_date_short).unwrap_or_default();
                let by = parse_date(&r.notice_by).map(fmt_date_short).unwrap_or_default();
                DashListRow::new(
                    vec![
                        r.client.clone(),
                        r.contract.clone(),
                        r.kind.label().to_string(),
                        on,
                        if r.notice_passed { format!("{by} (passed)") } else { by },
                        r.days_left.to_string(),
                        r.ticket.clone().unwrap_or_else(|| "Opens 30 days before".into()),
                    ],
                    r.ticket_id,
                    Some(r.client_id),
                )
            })
            .collect(),
        total: format!("{n} contract{}", if n == 1 { "" } else { "s" }),
    })
}
