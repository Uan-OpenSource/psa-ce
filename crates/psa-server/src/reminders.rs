//! Payment terms and overdue reminders (#57): a client's terms and billing address, the
//! reminder schedule (sent by the server's own beat), the overdue banner and the dashboard list.

use super::*;
use dashboard::{DashList, DashListRow};

impl Server {
    /// Overdue reminders due now, queued in the send log; `deliver_due` sends them right after.
    pub fn remind_due(&self, now: Ts) -> usize {
        let n = lk(&self.desk).run_reminders_due(now).unwrap_or(0);
        if n > 0 {
            self.publish("");
        }
        n
    }
}

#[derive(Serialize)]
pub(crate) struct TermsChoice {
    /// None: the company's terms.
    days: Option<i64>,
    label: String,
}

#[derive(Serialize)]
pub(crate) struct ClientTermsView {
    terms: ClientTerms,
    choices: Vec<TermsChoice>,
    /// Where reminders go now, in a sentence.
    reminders_to: String,
}

pub(crate) fn client_terms(s: &Ctx, client_id: Id) -> R<ClientTermsView> {
    let d = s.desk()?;
    let terms = d.client_terms(client_id)?;
    let company = d.company()?.terms_days;
    let mut choices = vec![TermsChoice { days: None, label: format!("Company default ({})", fmt_terms(company)) }];
    let mut days = vec![0, 7, 10, 15, 30, 45, 60];
    if let Some(own) = terms.terms_days {
        if !days.contains(&own) {
            days.push(own);
            days.sort();
        }
    }
    choices.extend(days.into_iter().map(|x| TermsChoice { days: Some(x), label: fmt_terms(x) }));
    let reminders_to = if terms.billing_email.trim().is_empty() {
        "Reminders go to the address the invoice was emailed to, else the recurring plan's, else the first contact with an email address.".to_string()
    } else {
        format!("Reminders go to {}.", terms.billing_email)
    };
    Ok(ClientTermsView { terms, choices, reminders_to })
}

pub(crate) fn set_client_terms(s: &Ctx, terms: ClientTerms) -> R<()> {
    s.desk()?.set_client_terms(&terms)
}

#[derive(Serialize)]
pub(crate) struct ReminderSettingsView {
    settings: ReminderSettings,
    /// "3, 14, 30".
    steps_text: String,
    /// Email is set up (reminders cannot go without it).
    mail_ready: bool,
    /// Overdue invoices now and how many have had a reminder.
    overdue_now: i64,
}

pub(crate) fn reminder_settings(s: &Ctx) -> R<ReminderSettingsView> {
    let d = s.desk()?;
    let settings = d.reminder_settings()?;
    Ok(ReminderSettingsView {
        steps_text: settings.steps.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(", "),
        settings,
        mail_ready: d.mail_settings()?.0.configured(),
        overdue_now: d.overdue_invoices(None, now())?.len() as i64,
    })
}

pub(crate) fn save_reminder_settings(s: &Ctx, enabled: bool, steps: String) -> R<()> {
    let steps = parse_reminder_steps(&steps)?;
    s.desk()?.set_reminder_settings(&ReminderSettings { enabled, steps })
}

#[derive(Serialize)]
pub(crate) struct OverdueBanner {
    sentence: String,
    invoices: i64,
}

/// The banner on a client's tickets and page: None when nothing is overdue. The amount shows
/// only to people who may see payments.
pub(crate) fn client_overdue(s: &Ctx, client_id: Id) -> R<Option<OverdueBanner>> {
    let money = s.access()?.view(Area::Payments);
    let d = s.desk()?;
    let o = d.client_overdue(client_id, now())?;
    if o.invoices == 0 {
        return Ok(None);
    }
    Ok(Some(OverdueBanner { sentence: o.sentence(&d.client(client_id)?.name, money), invoices: o.invoices }))
}

/// Overdue invoices (the list behind the dashboard's Overdue figure).
pub(crate) fn dashboard_overdue(s: &Ctx) -> R<DashList> {
    let d = s.desk()?;
    let t = now();
    let today = d.today(t)?;
    let rows = d.overdue_invoices(None, t)?;
    let sum: Cents = rows.iter().map(|r| r.owed()).sum();
    Ok(DashList {
        title: "Overdue invoices".into(),
        columns: vec!["Invoice".into(), "Client".into(), "Due".into(), "Days late".into(), "Reminders".into(), "Owed".into()],
        numeric: vec![false, false, false, true, false, true],
        rows: rows
            .iter()
            .map(|r| {
                let due = r.due_on.as_deref().and_then(|x| parse_date(x).ok());
                let sent: Vec<String> = d.invoice_reminders(r.id).unwrap_or_default().iter().filter(|x| x.mail_id.is_some()).map(|x| format!("{} d", x.step_days)).collect();
                DashListRow::new(
                    vec![
                        r.number.clone().unwrap_or_default(),
                        r.client.clone(),
                        due.map(fmt_date_short).unwrap_or_default(),
                        due.map(|x| days_late(x, today).to_string()).unwrap_or_default(),
                        if sent.is_empty() { "None".into() } else { sent.join(", ") },
                        fmt_money(r.owed()),
                    ],
                    None,
                    Some(r.client_id),
                )
            })
            .collect(),
        total: fmt_money(sum),
    })
}

/// The reminders an invoice has had, in sentences, for the invoice screen.
pub(crate) fn reminder_lines(d: &Desk, invoice_id: Id) -> R<Vec<String>> {
    let t = now();
    Ok(d.invoice_reminders(invoice_id)?.into_iter().map(|r| format!("{}-day reminder, {}: {}", r.step_days, short_local(r.at, t), r.note)).collect())
}
