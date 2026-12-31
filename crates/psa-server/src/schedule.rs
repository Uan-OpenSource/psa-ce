//! Schedule and dispatch (#40): a calendar per tech (day or week) and a dispatch board across
//! techs, both drawn from one view; booking a ticket by dropping it on a slot; on-site visits with
//! travel; time off; conflicts in sentences; each tech's working hours (an SLA business-hours
//! calendar); the signed-in person's day for the dashboard; and an iCal file per tech. Times are
//! the server's local time, like every other time the screens show.

use crate::*;
use chrono::{NaiveDate, TimeZone};

/// One block on the grid: the part of an entry that falls on one day of the view.
#[derive(Serialize)]
pub(crate) struct EntryBlock {
    /// Which day of the view (0 = the first).
    day: i64,
    /// Minutes from that day's midnight, travel included (the busy span).
    from_min: i64,
    to_min: i64,
}

#[derive(Serialize)]
pub(crate) struct EntryView {
    entry: ScheduleEntry,
    kind_label: &'static str,
    tech: String,
    /// "T-004821" and the ticket's title and client, when it is for a ticket.
    ticket_ref: String,
    ticket_title: String,
    client: String,
    /// "Mon Dec 14 09:00-10:30", travel named for a visit.
    when: String,
    /// The box values for editing: "2026-12-14T09:00".
    start_input: String,
    end_input: String,
    blocks: Vec<EntryBlock>,
    conflicts: Vec<String>,
}

#[derive(Serialize)]
pub(crate) struct TechDay {
    /// Working minutes of that day from midnight; None: not a working day.
    open_min: Option<i64>,
    close_min: Option<i64>,
}

#[derive(Serialize)]
pub(crate) struct TechColumn {
    id: Id,
    name: String,
    calendar_id: Option<Id>,
    calendar: String,
    days: Vec<TechDay>,
}

#[derive(Serialize)]
pub(crate) struct UnscheduledView {
    id: Id,
    reference: String,
    title: String,
    client: String,
    priority: String,
    assignee: String,
    assignee_id: Option<Id>,
    /// "Resolve 3h 10m", empty when no clock runs.
    sla: String,
    late: bool,
}

#[derive(Serialize)]
pub(crate) struct DispatchView {
    /// "2026-12-14", one per day of the view.
    dates: Vec<String>,
    /// "Mon Dec 14".
    day_labels: Vec<String>,
    techs: Vec<TechColumn>,
    /// Everyone active, for the pickers.
    people: Vec<Tech>,
    entries: Vec<EntryView>,
    unscheduled: Vec<UnscheduledView>,
    /// Business-hours calendars a tech can work to.
    calendars: Vec<ChoiceKv>,
    kinds: Vec<Choice<EntryKind>>,
    me: Id,
    /// "2026-12-15": today here.
    today: String,
}

/// What the entry form sends.
#[derive(Serialize, Deserialize, Debug, Clone)]
pub(crate) struct EntryForm {
    id: Option<Id>,
    tech_id: Id,
    kind: EntryKind,
    /// "T-004821", "4821" or empty.
    ticket: String,
    title: String,
    /// "2026-12-15T09:30".
    start: String,
    end: String,
    travel_before: String,
    travel_after: String,
    note: String,
}

fn midnight(d: NaiveDate) -> R<Ts> {
    chrono::Local.from_local_datetime(&d.and_hms_opt(0, 0, 0).unwrap_or_default()).earliest().map(|t| t.timestamp()).ok_or_else(|| "That day has no midnight here.".to_string())
}

fn local_date(ts: Ts) -> NaiveDate {
    chrono::Local.timestamp_opt(ts, 0).single().map(|t| t.date_naive()).unwrap_or_default()
}

fn hm(ts: Ts) -> String {
    chrono::Local.timestamp_opt(ts, 0).single().map(|t| t.format("%H:%M").to_string()).unwrap_or_default()
}

fn when_text(e: &ScheduleEntry) -> String {
    let day = chrono::Local.timestamp_opt(e.start, 0).single().map(|t| t.format("%a %b %-d").to_string()).unwrap_or_default();
    let same_day = local_date(e.start) == local_date(e.end - 1);
    let end = if same_day { hm(e.end) } else { format!("{} {}", chrono::Local.timestamp_opt(e.end, 0).single().map(|t| t.format("%a %b %-d").to_string()).unwrap_or_default(), hm(e.end)) };
    let travel = if e.kind == EntryKind::OnSite && (e.travel_before_min > 0 || e.travel_after_min > 0) { format!(" (travel {} min there, {} min back)", e.travel_before_min, e.travel_after_min) } else { String::new() };
    format!("{day} {}\u{2013}{end}{travel}", hm(e.start))
}

/// A ticket typed as "T-004821", "t4821" or "4821".
fn ticket_by_ref(d: &Desk, text: &str) -> R<Option<Id>> {
    let t = text.trim();
    if t.is_empty() {
        return Ok(None);
    }
    let digits: String = t.chars().filter(|c| c.is_ascii_digit()).collect();
    let n: i64 = digits.parse().map_err(|_| format!("{t} is not a ticket number."))?;
    d.ticket_id_by_number(n)?.map(Some).ok_or_else(|| format!("There is no ticket {t}."))
}

fn minutes_box(text: &str, what: &str) -> R<i64> {
    let t = text.trim();
    if t.is_empty() {
        return Ok(0);
    }
    t.parse::<i64>().map_err(|_| format!("Enter the travel {what} in whole minutes (0 to 480)."))
}

fn entry_view(d: &Desk, e: ScheduleEntry, names: &HashMap<Id, String>, day0: Option<(Ts, i64)>, conflicts: &[Conflict]) -> R<EntryView> {
    let (ticket_ref, ticket_title, client) = match e.ticket_id {
        Some(t) => {
            let tk = d.ticket(t)?;
            (d.reference(tk.number), tk.title.clone(), d.client(tk.client_id).map(|c| c.name).unwrap_or_default())
        }
        None => (String::new(), String::new(), String::new()),
    };
    let mut blocks = vec![];
    if let Some((start, days)) = day0 {
        let (bs, be) = e.busy();
        for i in 0..days {
            let ds = midnight(local_date(start) + chrono::Duration::days(i))?;
            let de = midnight(local_date(start) + chrono::Duration::days(i + 1))?;
            if bs < de && be > ds {
                blocks.push(EntryBlock { day: i, from_min: (bs.max(ds) - ds) / 60, to_min: (be.min(de) - ds) / 60 });
            }
        }
    }
    Ok(EntryView {
        kind_label: e.kind.label(),
        tech: names.get(&e.tech_id).cloned().unwrap_or_default(),
        ticket_ref,
        ticket_title,
        client,
        when: when_text(&e),
        start_input: input_local(e.start),
        end_input: input_local(e.end),
        blocks,
        conflicts: conflicts.iter().filter(|c| c.entry_id == e.id).map(|c| c.text.clone()).collect(),
        entry: e,
    })
}

/// The view for `from` (a date) and `days` (1 or 7) for some techs (empty: everyone active).
pub(crate) fn dispatch_view(s: &Ctx, techs: Vec<Id>, from: String, days: i64) -> R<DispatchView> {
    let me = s.user_id()?;
    let d = s.desk()?;
    let days = days.clamp(1, 14);
    let start = parse_date(&from)?;
    let t0 = midnight(start)?;
    let t1 = midnight(start + chrono::Duration::days(days))?;
    let all = d.techs()?;
    let names: HashMap<Id, String> = all.iter().map(|t| (t.id, t.name.clone())).collect();
    let chosen: Vec<Tech> = if techs.is_empty() { all.clone() } else { all.iter().filter(|t| techs.contains(&t.id)).cloned().collect() };
    let ids: Vec<Id> = chosen.iter().map(|t| t.id).collect();
    let conflicts = d.schedule_conflicts(&ids, t0, t1)?;
    let entries = d
        .schedule_entries(&ids, t0, t1)?
        .into_iter()
        .map(|(e, _)| entry_view(&d, e, &names, Some((t0, days)), &conflicts))
        .collect::<R<Vec<_>>>()?;
    let mut columns = vec![];
    for t in &chosen {
        let cal = d.tech_calendar(t.id)?;
        let mut tds = vec![];
        for i in 0..days {
            let day = start + chrono::Duration::days(i);
            let ds = midnight(day)?;
            // Working minutes from local midnight: the calendar's first and last open minute that day.
            let mut open: Option<i64> = None;
            let mut close: Option<i64> = None;
            for m in (0..24 * 60).step_by(15) {
                let at = ds + m * 60;
                if cal.business_seconds(at, at + 15 * 60) > 0 {
                    open.get_or_insert(m);
                    close = Some(m + 15);
                }
            }
            tds.push(TechDay { open_min: open, close_min: close });
        }
        columns.push(TechColumn { id: t.id, name: t.name.clone(), calendar_id: d.tech_calendar_choice(t.id)?, calendar: cal.name.clone(), days: tds });
    }
    let at = now();
    let unscheduled = d
        .unscheduled_tickets(if ids.len() == 1 { Some(ids[0]) } else { None }, now(), 250)?
        .into_iter()
        .map(|u| UnscheduledView { id: u.id, reference: d.reference(u.number), title: u.title, client: u.client, priority: u.priority, assignee: u.assignee_id.and_then(|a| names.get(&a).cloned()).unwrap_or_default(), assignee_id: u.assignee_id, sla: sla_cell(u.sla_due_at, u.sla_kind, at), late: u.sla_due_at.is_some_and(|x| x < at) })
        .collect();
    Ok(DispatchView {
        dates: (0..days).map(|i| date_text(start + chrono::Duration::days(i))).collect(),
        day_labels: (0..days).map(|i| (start + chrono::Duration::days(i)).format("%a %b %-d").to_string()).collect(),
        techs: columns,
        people: all,
        entries,
        unscheduled,
        calendars: d.calendars()?.into_iter().filter(|c| !c.retired).map(|c| ChoiceKv { value: c.id.to_string(), label: c.name }).collect(),
        kinds: EntryKind::ALL.iter().map(|k| Choice { key: *k, label: k.label() }).collect(),
        me,
        today: date_text(local_date(now())),
    })
}

/// A new entry needs Schedule: create; a change, Schedule: edit.
pub(crate) fn save_schedule_entry(s: &Ctx, form: EntryForm) -> R<Id> {
    s.access()?.require(Permission::Can(Area::Schedule, if form.id.is_some() { Verb::Edit } else { Verb::Create }))?;
    let by = s.me()?;
    let mut d = s.desk()?;
    let e = ScheduleEntry {
        id: form.id.unwrap_or(0),
        tech_id: form.tech_id,
        kind: form.kind,
        ticket_id: ticket_by_ref(&d, &form.ticket)?,
        title: form.title,
        start: parse_local_input(&form.start)?,
        end: parse_local_input(&form.end)?,
        travel_before_min: minutes_box(&form.travel_before, "before")?,
        travel_after_min: minutes_box(&form.travel_after, "after")?,
        note: form.note,
    };
    d.save_schedule_entry(&e, by, now())
}

/// A ticket dropped on a slot: an hour's work from `start` (or the ticket's next hour when it was
/// dropped on a tech's row with no time), and an unassigned ticket goes to that tech.
pub(crate) fn book_ticket(s: &Ctx, ticket_id: Id, tech_id: Id, start: String, minutes: i64) -> R<String> {
    let a = s.access()?;
    let by = s.me()?;
    let mut d = s.desk()?;
    let t = d.ticket(ticket_id)?;
    let at = parse_local_input(&start)?;
    let mins = if minutes <= 0 { 60 } else { minutes };
    let e = ScheduleEntry { id: 0, tech_id, kind: EntryKind::Work, ticket_id: Some(ticket_id), title: String::new(), start: at, end: at + mins * 60, travel_before_min: 0, travel_after_min: 0, note: String::new() };
    let id = d.save_schedule_entry(&e, by, now())?;
    let mut said = format!("{} booked for {}, {}.", d.reference(t.number), d.techs()?.into_iter().find(|x| x.id == tech_id).map(|x| x.name).unwrap_or_default(), when_text(&e));
    if t.assignee_id.is_none() && a.can(Permission::Can(Area::Tickets, Verb::Edit)) {
        d.assign(ticket_id, Some(tech_id), now())?;
        said.push_str(" It was unassigned, so it is now theirs.");
    }
    let _ = id;
    Ok(said)
}

pub(crate) fn remove_schedule_entry(s: &Ctx, id: Id) -> R<()> {
    let by = s.me()?;
    s.desk()?.remove_schedule_entry(id, by, now())
}

pub(crate) fn set_tech_calendar(s: &Ctx, tech_id: Id, calendar_id: Option<Id>) -> R<()> {
    s.desk()?.set_tech_calendar(tech_id, calendar_id)
}

/// The signed-in person's entries from now to the end of tomorrow, for My work.
pub(crate) fn my_schedule(s: &Ctx) -> R<Vec<EntryView>> {
    let me = s.user_id()?;
    let d = s.desk()?;
    let t = now();
    let end = midnight(local_date(t) + chrono::Duration::days(2))?;
    let names: HashMap<Id, String> = d.techs()?.into_iter().map(|x| (x.id, x.name)).collect();
    let conflicts = d.schedule_conflicts(&[me], t, end)?;
    d.schedule_entries(&[me], t, end)?.into_iter().map(|(e, _)| entry_view(&d, e, &names, None, &conflicts)).collect()
}

/// A tech's schedule from 30 days back on as an iCal file, saved in Exports.
pub(crate) fn export_schedule_ics(s: &Ctx, tech_id: Id) -> R<SavedFile> {
    let d = s.desk()?;
    let tech = d.techs()?.into_iter().find(|t| t.id == tech_id).ok_or("Choose someone active.")?;
    let t = now();
    let mut events = vec![];
    for (e, updated) in d.schedule_entries(&[tech_id], t - 30 * 86_400, i64::MAX / 4)? {
        let (ticket, location) = match e.ticket_id {
            Some(id) => {
                let tk = d.ticket(id)?;
                let client = d.client(tk.client_id)?;
                let loc = if e.kind == EntryKind::OnSite { d.locations(client.id)?.into_iter().next().map(|l| format!("{}, {}", l.name, l.address.replace('\n', ", "))).unwrap_or_default() } else { String::new() };
                (format!("{} {} ({})", d.reference(tk.number), tk.title, client.name), loc)
            }
            None => (String::new(), String::new()),
        };
        events.push(IcsEvent { entry: e, ticket, location, updated });
    }
    let body = ics_calendar(&tech.name, "psa.local", &events, t);
    let file = tech.name.chars().map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '-' }).collect::<String>();
    Ok(SavedFile { folder: "Exports".into(), name: format!("schedule-{file}.ics"), data: base64(body.as_bytes()) })
}
