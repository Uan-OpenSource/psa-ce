//! Timesheets and approval (#29): your own timesheet per period, submitting it, and approving or
//! returning other people's with the "Approve timesheets" permission.

use super::*;
use psa_store::SheetDetail;

#[derive(Serialize)]
pub(crate) struct SheetDay {
    /// "2026-12-14".
    date: String,
    /// "Mon 14".
    label: String,
    minutes: i64,
    text: String,
}

/// One week of the period, for the day cards (#105).
#[derive(Serialize)]
pub(crate) struct SheetWeek {
    /// "Dec 14 to Dec 20, 2026".
    label: String,
    minutes: i64,
    billable_minutes: i64,
    /// "12.50 h, 10.00 h billable".
    total: String,
    days: Vec<SheetDay>,
}

#[derive(Serialize)]
pub(crate) struct SheetStepView {
    what: &'static str,
    by: String,
    when: String,
    note: String,
}

#[derive(Serialize)]
pub(crate) struct SheetEntryView {
    entry: TimeRow,
    started: String,
    time: String,
    /// "2026-12-14": the day it started, for its card.
    day: String,
}

#[derive(Serialize)]
pub(crate) struct TimesheetView {
    summary: SheetSummary,
    state_label: &'static str,
    /// "12.5 h, 10.0 h billable".
    total: String,
    weeks: Vec<SheetWeek>,
    entries: Vec<SheetEntryView>,
    steps: Vec<SheetStepView>,
    /// A day in the period before and after, to move between periods.
    prev_day: String,
    next_day: String,
    /// Shown on your own: whether Submit is offered.
    can_submit: bool,
    period_kind: TimesheetPeriodKind,
}

const WD: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];

fn view(d: &Desk, x: SheetDetail, own: bool, t: Ts) -> R<TimesheetView> {
    let names: HashMap<Id, String> = d.techs()?.into_iter().map(|p| (p.id, p.name)).collect();
    let start = parse_date(&x.summary.start_on)?;
    let end = parse_date(&x.summary.end_on)?;
    let kind = d.timesheet_kind()?;
    let zone = d.billing_zone()?;
    let entries: Vec<SheetEntryView> = x
        .entries
        .into_iter()
        .map(|e| SheetEntryView {
            started: short_local(e.started_at, t),
            time: format!("{}{}", fmt_minutes(e.minutes), if e.running { " (running)" } else { "" }),
            day: date_text(date_in_zone(&zone, e.started_at)),
            entry: e,
        })
        .collect();
    let weeks = sheet_weeks(&SheetPeriod { start, end: end + DateSpan::days(1) })
        .into_iter()
        .map(|w| {
            let days: Vec<SheetDay> = w
                .iter()
                .map(|day| {
                    let date = date_text(*day);
                    let m = x.days.iter().find(|(d, _)| d == day).map_or(0, |(_, m)| *m);
                    SheetDay { label: format!("{} {}", WD[day.weekday().num_days_from_monday() as usize], day.day()), minutes: m, text: if m > 0 { fmt_minutes(m) } else { String::new() }, date }
                })
                .collect();
            let minutes = days.iter().map(|d| d.minutes).sum();
            let billable_minutes = entries.iter().filter(|e| e.entry.billable && days.iter().any(|d| d.date == e.day)).map(|e| e.entry.minutes).sum();
            SheetWeek {
                label: SheetPeriod { start: w[0], end: w[w.len() - 1] + DateSpan::days(1) }.label(),
                total: format!("{} h, {} h billable", fmt_hours(minutes), fmt_hours(billable_minutes)),
                minutes,
                billable_minutes,
                days,
            }
        })
        .collect();
    Ok(TimesheetView {
        state_label: x.summary.state.label(),
        total: format!("{} h, {} h billable", fmt_hours(x.summary.minutes), fmt_hours(x.summary.billable_minutes)),
        weeks,
        entries,
        steps: x
            .steps
            .iter()
            .map(|(st, by, at, note)| SheetStepView {
                what: match st {
                    SheetState::Submitted => "Submitted",
                    SheetState::Approved => "Approved",
                    SheetState::Returned => "Returned",
                    SheetState::Open => "Opened",
                },
                by: by.and_then(|b| names.get(&b).cloned()).unwrap_or_default(),
                when: short_local(*at, t),
                note: note.clone(),
            })
            .collect(),
        prev_day: date_text(start - DateSpan::days(1)),
        next_day: date_text(end + DateSpan::days(1)),
        can_submit: own && matches!(x.summary.state, SheetState::Open | SheetState::Returned) && x.summary.minutes > 0,
        period_kind: kind,
        summary: x.summary,
    })
}

fn day_or_today(d: &Desk, day: Option<String>) -> R<NaiveDate> {
    match day.filter(|x| !x.trim().is_empty()) {
        Some(x) => parse_date(&x),
        None => d.today(now()),
    }
}

/// Your own timesheet for the period containing `day` (today when empty).
pub(crate) fn my_timesheet(s: &Ctx, day: Option<String>) -> R<TimesheetView> {
    let me = s.user_id()?;
    let d = s.desk()?;
    let t = now();
    let day = day_or_today(&d, day)?;
    let x = d.timesheet_for(me, day, t)?;
    view(&d, x, true, t)
}

pub(crate) fn submit_timesheet(s: &Ctx, day: String) -> R<String> {
    let me = s.user_id()?;
    let mut d = s.desk()?;
    let t = now();
    let day = parse_date(&day)?;
    d.submit_timesheet(me, day, t)?;
    let x = d.timesheet_for(me, day, t)?;
    Ok(format!("Submitted {}: {} h. Its time is locked until it is approved or returned.", x.summary.period, fmt_hours(x.summary.minutes)))
}

pub(crate) fn timesheets_to_approve(s: &Ctx) -> R<Vec<SheetSummary>> {
    s.desk()?.timesheets_to_approve(now())
}

pub(crate) fn timesheet(s: &Ctx, id: Id) -> R<TimesheetView> {
    let me = s.user_id()?;
    let d = s.desk()?;
    let t = now();
    let x = d.timesheet(id, t)?;
    let own = x.summary.tech_id == me;
    view(&d, x, own, t)
}

pub(crate) fn approve_timesheet(s: &Ctx, id: Id) -> R<()> {
    let me = s.user_id()?;
    s.desk()?.decide_timesheet(id, SheetState::Approved, me, "", now())
}

pub(crate) fn return_timesheet(s: &Ctx, id: Id, note: String) -> R<()> {
    let me = s.user_id()?;
    s.desk()?.decide_timesheet(id, SheetState::Returned, me, &note, now())
}

#[derive(Serialize)]
pub(crate) struct PeriodChoice {
    key: TimesheetPeriodKind,
    label: &'static str,
}

pub(crate) fn timesheet_periods(s: &Ctx) -> R<(TimesheetPeriodKind, Vec<PeriodChoice>)> {
    Ok((s.desk()?.timesheet_kind()?, TimesheetPeriodKind::ALL.iter().map(|k| PeriodChoice { key: *k, label: k.label() }).collect()))
}

pub(crate) fn set_timesheet_period(s: &Ctx, kind: TimesheetPeriodKind) -> R<()> {
    s.desk()?.set_timesheet_kind(kind)
}

/// Submitted timesheets (the list behind the dashboard figure).
pub(crate) fn dashboard_timesheets(s: &Ctx) -> R<DashList> {
    let rows = s.desk()?.timesheets_to_approve(now())?;
    let t = now();
    let total: i64 = rows.iter().map(|r| r.minutes).sum();
    Ok(DashList {
        title: "Timesheets to approve".into(),
        columns: vec!["Person".into(), "Period".into(), "Hours".into(), "Billable".into(), "Submitted".into()],
        numeric: vec![false, false, true, true, false],
        rows: rows
            .iter()
            .map(|r| DashListRow::new(vec![r.tech.clone(), r.period.clone(), fmt_hours(r.minutes), fmt_hours(r.billable_minutes), r.submitted_at.map(|a| short_local(a, t)).unwrap_or_default()], None, None))
            .collect(),
        total: format!("{} timesheet{}, {} h", rows.len(), if rows.len() == 1 { "" } else { "s" }, fmt_hours(total)),
    })
}
