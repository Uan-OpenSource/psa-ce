//! Schedule and dispatch (#40): who is booked for what and when. A schedule entry puts a tech on
//! a ticket (work at the desk or an on-site visit with travel before and after), or marks time
//! off or other blocked time. Rules (each tested here or in the store):
//!
//! 1. An entry belongs to one tech and has a start and an end (end after start; work and visits at
//!    most 12 hours, time off and blocked time at most 31 days). A work entry or visit may name a
//!    ticket; time off never does. A title is required unless a ticket names it.
//! 2. An on-site visit carries travel before and after (0 to 8 hours each). Travel is part of the
//!    time the tech is busy: the busy span is start minus travel before to end plus travel after.
//! 3. Conflicts are shown, never refused (a dispatcher may double-book on purpose): an entry whose
//!    busy span overlaps another entry of the same tech, overlaps that tech's time off, or falls
//!    outside the tech's working hours (the business-hours calendar chosen for the tech, else the
//!    default SLA calendar; holidays count as closed). Time off itself is never "outside hours".
//! 4. Removing an entry keeps it (removed by whom and when) out of every view; changes are new
//!    versions of the same row with who changed it last.
//! 5. The unscheduled list: active tickets with no entry from now on, the tech's own first.
//! 6. iCal export per tech: a read-only `.ics` file of that tech's entries from 30 days back on,
//!    times in UTC, one VEVENT per entry (travel folded into a visit's DESCRIPTION), lines folded
//!    at 75 octets and text escaped as RFC 5545 says.

use crate::{Calendar, Id, Ts};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum EntryKind {
    /// Work on a ticket (remote or at the desk).
    #[default]
    Work,
    /// An on-site visit, with travel before and after.
    OnSite,
    TimeOff,
    /// Other blocked time (training, a meeting).
    Blocked,
}

impl EntryKind {
    pub const ALL: [EntryKind; 4] = [EntryKind::Work, EntryKind::OnSite, EntryKind::TimeOff, EntryKind::Blocked];
    pub fn key(self) -> &'static str {
        match self {
            EntryKind::Work => "work",
            EntryKind::OnSite => "on_site",
            EntryKind::TimeOff => "time_off",
            EntryKind::Blocked => "blocked",
        }
    }
    pub fn from_key(s: &str) -> EntryKind {
        EntryKind::ALL.into_iter().find(|k| k.key() == s).unwrap_or_default()
    }
    pub fn label(self) -> &'static str {
        match self {
            EntryKind::Work => "Work",
            EntryKind::OnSite => "On-site visit",
            EntryKind::TimeOff => "Time off",
            EntryKind::Blocked => "Blocked",
        }
    }
    fn max_minutes(self) -> i64 {
        match self {
            EntryKind::Work | EntryKind::OnSite => 12 * 60,
            EntryKind::TimeOff | EntryKind::Blocked => 31 * 24 * 60,
        }
    }
}

/// One entry as kept.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct ScheduleEntry {
    /// 0 for one not saved yet.
    pub id: Id,
    pub tech_id: Id,
    pub kind: EntryKind,
    pub ticket_id: Option<Id>,
    pub title: String,
    pub start: Ts,
    pub end: Ts,
    pub travel_before_min: i64,
    pub travel_after_min: i64,
    pub note: String,
}

pub const ENTRY_TITLE_MAX: usize = 120;
pub const TRAVEL_MAX_MIN: i64 = 8 * 60;

impl ScheduleEntry {
    /// When the tech is taken up: travel included for a visit.
    pub fn busy(&self) -> (Ts, Ts) {
        if self.kind == EntryKind::OnSite {
            (self.start - self.travel_before_min * 60, self.end + self.travel_after_min * 60)
        } else {
            (self.start, self.end)
        }
    }
}

pub fn validate_entry(e: &ScheduleEntry) -> Result<(), String> {
    if e.end <= e.start {
        return Err("The end must be after the start.".into());
    }
    let mins = (e.end - e.start) / 60;
    if mins > e.kind.max_minutes() {
        return Err(match e.kind {
            EntryKind::Work | EntryKind::OnSite => "Book work or a visit for at most 12 hours; add another entry for the next day.".into(),
            _ => "Time off and blocked time last at most 31 days at a time.".into(),
        });
    }
    if e.kind == EntryKind::TimeOff && e.ticket_id.is_some() {
        return Err("Time off is not for a ticket.".into());
    }
    if e.kind != EntryKind::OnSite && (e.travel_before_min != 0 || e.travel_after_min != 0) {
        return Err("Only an on-site visit has travel time.".into());
    }
    for t in [e.travel_before_min, e.travel_after_min] {
        if !(0..=TRAVEL_MAX_MIN).contains(&t) {
            return Err("Travel is 0 to 8 hours each way.".into());
        }
    }
    let t = e.title.trim();
    if t.is_empty() && e.ticket_id.is_none() {
        return Err("Give the entry a title, or choose a ticket.".into());
    }
    if t.chars().count() > ENTRY_TITLE_MAX {
        return Err(format!("Keep the title under {ENTRY_TITLE_MAX} characters."));
    }
    if e.note.chars().count() > 2000 {
        return Err("Keep the note under 2000 characters.".into());
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConflictKind {
    Overlap,
    TimeOff,
    OutsideHours,
}

/// Why an entry is flagged, in a sentence, with the other entry when there is one.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Conflict {
    pub entry_id: Id,
    pub kind: ConflictKind,
    pub other_id: Option<Id>,
    pub text: String,
}

fn overlaps(a: (Ts, Ts), b: (Ts, Ts)) -> bool {
    a.0 < b.1 && b.0 < a.1
}

/// Every conflict among one tech's entries, given the tech's working-hours calendar. `entries`
/// are that tech's live entries (any order); `title_of` names an entry for the sentence.
pub fn conflicts(entries: &[ScheduleEntry], hours: Option<&Calendar>) -> Vec<Conflict> {
    let mut out = vec![];
    for e in entries {
        if e.kind == EntryKind::TimeOff {
            continue;
        }
        for o in entries.iter().filter(|o| o.id != e.id) {
            if !overlaps(e.busy(), o.busy()) {
                continue;
            }
            let (kind, text) = if o.kind == EntryKind::TimeOff {
                (ConflictKind::TimeOff, format!("During time off ({})", entry_name(o)))
            } else {
                (ConflictKind::Overlap, format!("Overlaps {}", entry_name(o)))
            };
            out.push(Conflict { entry_id: e.id, kind, other_id: Some(o.id), text });
        }
        if let Some(c) = hours {
            let (s, t) = e.busy();
            if c.business_seconds(s, t) < t - s {
                out.push(Conflict { entry_id: e.id, kind: ConflictKind::OutsideHours, other_id: None, text: format!("Outside working hours ({})", c.name) });
            }
        }
    }
    out
}

fn entry_name(e: &ScheduleEntry) -> String {
    if e.title.trim().is_empty() {
        e.kind.label().to_string()
    } else {
        e.title.trim().to_string()
    }
}

// ---------------------------------------------------------------- iCal (RFC 5545)

/// Text escaped for an iCal value: backslash, semicolon, comma and newlines.
pub fn ics_escape(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '\\' => o.push_str("\\\\"),
            ';' => o.push_str("\\;"),
            ',' => o.push_str("\\,"),
            '\n' => o.push_str("\\n"),
            '\r' => {}
            c => o.push(c),
        }
    }
    o
}

/// One content line folded at 75 octets (never inside a UTF-8 character), CRLF ended.
pub fn ics_fold(line: &str) -> String {
    let mut out = String::new();
    let mut count = 0;
    for ch in line.chars() {
        let n = ch.len_utf8();
        if count + n > 75 {
            out.push_str("\r\n ");
            count = 1;
        }
        out.push(ch);
        count += n;
    }
    out.push_str("\r\n");
    out
}

fn ics_time(ts: Ts) -> String {
    let (y, mo, d) = crate::civil_from_days(ts.div_euclid(86_400));
    let s = ts.rem_euclid(86_400);
    format!("{y:04}{mo:02}{d:02}T{:02}{:02}{:02}Z", s / 3600, (s % 3600) / 60, s % 60)
}

/// What one exported event says.
#[derive(Debug, Clone, PartialEq)]
pub struct IcsEvent {
    pub entry: ScheduleEntry,
    /// "T-004821 Printer offline (Acme)"; empty for entries without a ticket.
    pub ticket: String,
    pub location: String,
    pub updated: Ts,
}

/// A tech's calendar as an .ics file (read-only: no METHOD, so calendars import it as a copy).
pub fn ics_calendar(tech: &str, host: &str, events: &[IcsEvent], now: Ts) -> String {
    let mut s = String::new();
    for l in ["BEGIN:VCALENDAR", "VERSION:2.0", "PRODID:-//PSA//Schedule//EN", "CALSCALE:GREGORIAN"] {
        s.push_str(&ics_fold(l));
    }
    s.push_str(&ics_fold(&format!("X-WR-CALNAME:{}", ics_escape(&format!("PSA schedule: {tech}")))));
    for ev in events {
        let e = &ev.entry;
        let summary = if !e.title.trim().is_empty() { e.title.trim().to_string() } else if !ev.ticket.is_empty() { ev.ticket.clone() } else { e.kind.label().to_string() };
        let mut desc = vec![e.kind.label().to_string()];
        if !ev.ticket.is_empty() {
            desc.push(format!("Ticket: {}", ev.ticket));
        }
        if e.kind == EntryKind::OnSite {
            desc.push(format!("Travel: {} min before, {} min after", e.travel_before_min, e.travel_after_min));
        }
        if !e.note.trim().is_empty() {
            desc.push(e.note.trim().to_string());
        }
        let (start, end) = e.busy();
        s.push_str(&ics_fold("BEGIN:VEVENT"));
        s.push_str(&ics_fold(&format!("UID:psa-schedule-{}@{}", e.id, host)));
        s.push_str(&ics_fold(&format!("DTSTAMP:{}", ics_time(now))));
        s.push_str(&ics_fold(&format!("LAST-MODIFIED:{}", ics_time(ev.updated))));
        s.push_str(&ics_fold(&format!("DTSTART:{}", ics_time(start))));
        s.push_str(&ics_fold(&format!("DTEND:{}", ics_time(end))));
        s.push_str(&ics_fold(&format!("SUMMARY:{}", ics_escape(&summary))));
        s.push_str(&ics_fold(&format!("DESCRIPTION:{}", ics_escape(&desc.join("\n")))));
        if !ev.location.trim().is_empty() {
            s.push_str(&ics_fold(&format!("LOCATION:{}", ics_escape(ev.location.trim()))));
        }
        if e.kind == EntryKind::TimeOff {
            s.push_str(&ics_fold("TRANSP:OPAQUE"));
            s.push_str(&ics_fold("CATEGORIES:Time off"));
        }
        s.push_str(&ics_fold("END:VEVENT"));
    }
    s.push_str(&ics_fold("END:VCALENDAR"));
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::WorkDay;

    const MON9: Ts = 1_797_238_800; // Monday 2026-12-14 09:00 UTC

    fn e(id: Id, kind: EntryKind, start: Ts, mins: i64) -> ScheduleEntry {
        ScheduleEntry { id, tech_id: 1, kind, ticket_id: None, title: format!("E{id}"), start, end: start + mins * 60, travel_before_min: 0, travel_after_min: 0, note: String::new() }
    }

    fn nine_to_five() -> Calendar {
        Calendar {
            id: 1,
            name: "Office hours".into(),
            time_zone: "UTC".into(),
            week: (0..7).map(|d| (d < 5).then_some(WorkDay { start_min: 9 * 60, end_min: 17 * 60 })).collect(),
            holidays: vec!["2026-12-25".into()],
            retired: false,
        }
    }

    #[test]
    fn entries_are_checked() {
        assert!(validate_entry(&e(1, EntryKind::Work, MON9, 60)).is_ok());
        assert!(validate_entry(&e(1, EntryKind::Work, MON9, 0)).unwrap_err().contains("after the start"));
        assert!(validate_entry(&e(1, EntryKind::Work, MON9, 13 * 60)).unwrap_err().contains("12 hours"));
        assert!(validate_entry(&e(1, EntryKind::TimeOff, MON9, 5 * 24 * 60)).is_ok());
        assert!(validate_entry(&ScheduleEntry { ticket_id: Some(3), ..e(1, EntryKind::TimeOff, MON9, 60) }).unwrap_err().contains("not for a ticket"));
        assert!(validate_entry(&ScheduleEntry { travel_before_min: 30, ..e(1, EntryKind::Work, MON9, 60) }).unwrap_err().contains("on-site"));
        assert!(validate_entry(&ScheduleEntry { travel_before_min: 600, ..e(1, EntryKind::OnSite, MON9, 60) }).unwrap_err().contains("8 hours"));
        assert!(validate_entry(&ScheduleEntry { title: " ".into(), ..e(1, EntryKind::Work, MON9, 60) }).unwrap_err().contains("title"));
        assert!(validate_entry(&ScheduleEntry { title: " ".into(), ticket_id: Some(4), ..e(1, EntryKind::Work, MON9, 60) }).is_ok(), "a ticket names it");
    }

    #[test]
    fn travel_counts_as_busy_and_conflicts_are_found() {
        let visit = ScheduleEntry { travel_before_min: 30, travel_after_min: 45, ..e(1, EntryKind::OnSite, MON9 + 3600, 60) }; // 10:00-11:00, busy 9:30-11:45
        assert_eq!(visit.busy(), (MON9 + 1800, MON9 + 2 * 3600 + 45 * 60));
        let before = e(2, EntryKind::Work, MON9, 30); // 9:00-9:30 touches, no overlap
        let after = e(3, EntryKind::Work, MON9 + 2 * 3600 + 30 * 60, 30); // 11:30-12:00 inside the drive back
        let off = e(4, EntryKind::TimeOff, MON9 + 6 * 3600, 3 * 60); // 15:00-18:00
        let late = e(5, EntryKind::Work, MON9 + 7 * 3600, 90); // 16:00-17:30, time off and after hours
        let all = vec![visit, before, after, off, late];
        let c = conflicts(&all, Some(&nine_to_five()));
        let of = |id: Id| c.iter().filter(|x| x.entry_id == id).map(|x| x.kind).collect::<Vec<_>>();
        assert_eq!(of(1), vec![ConflictKind::Overlap], "the visit's drive back overlaps E3");
        assert_eq!(of(2), vec![], "back to back is fine");
        assert_eq!(of(3), vec![ConflictKind::Overlap]);
        assert_eq!(of(4), vec![], "time off is never flagged itself");
        assert_eq!(of(5), vec![ConflictKind::TimeOff, ConflictKind::OutsideHours]);
        assert!(c.iter().any(|x| x.entry_id == 5 && x.text == "During time off (E4)"));
        assert!(c.iter().any(|x| x.entry_id == 5 && x.text == "Outside working hours (Office hours)"));
        // A holiday is closed.
        let xmas = e(6, EntryKind::Work, MON9 + 11 * 86_400, 60);
        assert_eq!(conflicts(&[xmas], Some(&nine_to_five()))[0].kind, ConflictKind::OutsideHours);
        assert!(conflicts(&[e(7, EntryKind::Work, MON9 - 3 * 3600, 60)], None).is_empty(), "no calendar: hours are not checked");
    }

    #[test]
    fn ical_is_escaped_folded_and_in_utc() {
        let ev = IcsEvent {
            entry: ScheduleEntry { travel_before_min: 30, travel_after_min: 15, note: "Bring the spare PSU; ask for Dana, front desk".into(), ..e(9, EntryKind::OnSite, MON9, 60) },
            ticket: "T-004821 Printer offline, Acme".into(),
            location: "1 Main St, Springfield".into(),
            updated: MON9 - 60,
        };
        let s = ics_calendar("Robin Tech", "psa.local", &[ev], MON9 - 30);
        assert!(s.starts_with("BEGIN:VCALENDAR\r\nVERSION:2.0\r\n") && s.ends_with("END:VCALENDAR\r\n"));
        assert!(s.contains("UID:psa-schedule-9@psa.local\r\n"));
        assert!(s.contains("DTSTART:20261214T083000Z\r\n") && s.contains("DTEND:20261214T101500Z\r\n"), "travel included: {s}");
        assert!(s.contains("LOCATION:1 Main St\\, Springfield\r\n"));
        assert!(s.contains("SUMMARY:E9\r\n"));
        assert!(s.contains("Bring the spare PSU\\; ask for Dana"), "{s}");
        for line in s.split("\r\n") {
            assert!(line.len() <= 75, "folded: {line:?}");
        }
        let unfolded = s.replace("\r\n ", "");
        assert!(unfolded.contains("DESCRIPTION:On-site visit\\nTicket: T-004821 Printer offline\\, Acme\\nTravel: 30 min before\\, 15 min after\\nBring the spare PSU\\; ask for Dana\\, front desk"), "{unfolded}");
        let long = ics_fold(&"é".repeat(60));
        assert!(long.split("\r\n").all(|l| l.len() <= 75) && long.replace("\r\n ", "").trim_end() == "é".repeat(60));
    }
}
