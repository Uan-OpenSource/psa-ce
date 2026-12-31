//! Active timers (#60): everyone's running timers, the long ones flagged; stopping someone
//! else's with a note (logged).

use super::*;

#[derive(Serialize)]
pub(crate) struct ActiveTimerView {
    timer: ActiveTimer,
    /// "Dec 14 08:02".
    started: String,
    /// "9h 12m".
    running: String,
}

#[derive(Serialize)]
pub(crate) struct ActiveTimersView {
    timers: Vec<ActiveTimerView>,
    long_hours: i64,
    long_count: i64,
    /// The latest stops of someone else's timer, in sentences.
    stops: Vec<String>,
}

pub(crate) fn active_timers(s: &Ctx) -> R<ActiveTimersView> {
    let d = s.desk()?;
    let t = now();
    let timers: Vec<ActiveTimerView> = d
        .active_timers(t)?
        .into_iter()
        .map(|x| ActiveTimerView { started: short_local(x.started_at, t), running: fmt_minutes(x.minutes), timer: x })
        .collect();
    let names: std::collections::HashMap<Id, String> = d.techs()?.into_iter().map(|x| (x.id, x.name)).collect();
    let stops = d
        .timer_stops()?
        .into_iter()
        .take(20)
        .map(|x| {
            let by = x.stopped_by.and_then(|b| names.get(&b).cloned()).unwrap_or_else(|| "The server".into());
            let whose = names.get(&x.tech_id).cloned().unwrap_or_default();
            format!("{}: {by} stopped {whose}'s timer. {}", short_local(x.at, t), x.note)
        })
        .collect();
    Ok(ActiveTimersView { long_count: timers.iter().filter(|x| x.timer.long).count() as i64, timers, long_hours: d.long_timer_hours()?, stops })
}

pub(crate) fn stop_tech_timer(s: &Ctx, tech_id: Id, note: String) -> R<String> {
    let by = s.me()?;
    let mut d = s.desk()?;
    let e = d.stop_timer_for(tech_id, by, &note, now())?;
    let who = d.techs()?.into_iter().find(|x| x.id == tech_id).map(|x| x.name).unwrap_or_default();
    let mins = (e.ended_at.unwrap_or(e.started_at) - e.started_at).max(0) / 60;
    Ok(format!("Stopped {who}'s timer; {} kept on {}.", fmt_minutes(mins), d.reference(d.ticket(e.ticket_id)?.number)))
}

pub(crate) fn long_timer_hours(s: &Ctx) -> R<i64> {
    s.desk()?.long_timer_hours()
}

pub(crate) fn set_long_timer_hours(s: &Ctx, hours: i64) -> R<()> {
    s.desk()?.set_long_timer_hours(hours)
}
