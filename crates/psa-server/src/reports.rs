//! Reports (#36): each report over a date range, on screen and saved as PDF or CSV. The lists
//! come from the store and every figure from `psa_core::reports`. A saved file goes back to the
//! desktop that asked (the shell writes it into its documents folder, Reports).

use super::*;

/// A file for the asking desktop to save in its documents folder: the subfolder (Reports or
/// Exports), a plain name, and the bytes as base64.
#[derive(Serialize, Deserialize)]
pub struct SavedFile {
    pub folder: String,
    pub name: String,
    pub data: String,
}

/// The Reports folder in the documents folder.
pub const REPORTS_FOLDER: &str = "Reports";

fn build(s: &Ctx, kind: ReportKind, from: &str, to: &str) -> R<ReportView> {
    let access = s.access()?;
    if kind == ReportKind::Revenue {
        access.require(Permission::Can(Area::DashboardMoney, Verb::View))?;
    }
    let (f, t) = report_range(from, to)?;
    let d = s.desk()?;
    let n = now();
    let when = |ts: Ts| short_local(ts, n);
    let mut v = match kind {
        ReportKind::Tickets => tickets_view(&d.report_tickets(f, t)?, f, t, n, &when),
        ReportKind::Sla => sla_view(&d.report_sla(f, t, n)?, &d.priority_defs()?, f, t, &when),
        ReportKind::Utilisation => utilisation_view(&d.report_time(f, t, n)?, f, t, &when),
        ReportKind::Revenue => revenue_view(&d.report_revenue(f, t)?, f, t),
        ReportKind::Profit => {
            access.require(Permission::Do(Action::SeeCosts))?;
            access.require(Permission::Can(Area::DashboardMoney, Verb::View))?;
            profit_view(&d.report_profit(f, t)?, f, t)
        }
        ReportKind::Assignments => {
            access.require(Permission::Can(Area::Tickets, Verb::View))?;
            assignments_view(&d.report_assignments(f, t)?, f, t, &when)
        }
        ReportKind::Satisfaction => satisfaction_view(&d.report_surveys(f, t)?, d.survey_settings()?.low_score, f, t, &when),
    };
    // #63: ticket titles only for people who may see tickets; the counts stay for everyone.
    if !access.view(Area::Tickets) {
        report_without_ticket_list(&mut v);
    }
    Ok(v)
}

pub(crate) fn report(s: &Ctx, kind: ReportKind, from: String, to: String) -> R<ReportView> {
    build(s, kind, &from, &to)
}

/// The report as a file: `format` is "pdf" or "csv".
pub(crate) fn save_report(s: &Ctx, kind: ReportKind, from: String, to: String, format: String) -> R<SavedFile> {
    let r = build(s, kind, &from, &to)?;
    let stem = report_file_stem(&r);
    let (name, bytes) = match format.as_str() {
        "pdf" => (format!("{stem}.pdf"), psa_pdf::report_pdf(&r)),
        "csv" => (format!("{stem}.csv"), report_csv(&r).into_bytes()),
        _ => return Err("Save as PDF or CSV.".into()),
    };
    Ok(SavedFile { folder: REPORTS_FOLDER.into(), name, data: base64(&bytes) })
}

/// The first and last day of this month, last month, the last 30 days and this year, in the
/// billing time zone, for the screen's quick picks.
#[derive(Serialize)]
pub(crate) struct ReportPick {
    label: String,
    from: String,
    to: String,
}

pub(crate) fn report_picks(s: &Ctx) -> R<Vec<ReportPick>> {
    let today = s.desk()?.today(now())?;
    let first = today.with_day(1).unwrap_or(today);
    let last_month_end = first.pred_opt().unwrap_or(first);
    let last_month = last_month_end.with_day(1).unwrap_or(last_month_end);
    let p = |label: &str, f: NaiveDate, t: NaiveDate| ReportPick { label: label.into(), from: date_text(f), to: date_text(t) };
    Ok(vec![
        p("This month", first, today),
        p("Last month", last_month, last_month_end),
        p("Last 30 days", today - DateSpan::days(29), today),
        p("This year", today.with_ordinal(1).unwrap_or(today), today),
    ])
}
