//! Business-hours calendars: working hours per weekday in a time zone, plus holidays.
//! SLA time counts only inside them. Every function takes times as unix seconds (UTC) and
//! works the calendar out in its own time zone, so daylight-saving changes and calendars
//! in other zones need nothing from the caller.

use crate::{Id, Ts};
use chrono::{Datelike, Duration, LocalResult, NaiveDate, NaiveDateTime, TimeZone};
use chrono_tz::Tz;
use serde::{Deserialize, Serialize};

/// One day's working hours, minutes after local midnight: [start, end).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkDay {
    pub start_min: u32,
    pub end_min: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Calendar {
    pub id: Id,
    pub name: String,
    /// IANA name, such as "America/New_York" or "UTC".
    pub time_zone: String,
    /// Seven days, Monday first; None is a closed day.
    pub week: Vec<Option<WorkDay>>,
    /// Local dates "YYYY-MM-DD" with no working hours.
    pub holidays: Vec<String>,
    pub retired: bool,
}

pub const WEEKDAYS: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];

/// How far the deadline search looks ahead before giving up (about ten years).
const SEARCH_DAYS: i64 = 3700;

impl Calendar {
    /// Every day, all day, in UTC: the same as wall-clock time.
    pub fn always(id: Id, name: &str) -> Calendar {
        Calendar {
            id,
            name: name.into(),
            time_zone: "UTC".into(),
            week: vec![Some(WorkDay { start_min: 0, end_min: 1440 }); 7],
            holidays: vec![],
            retired: false,
        }
    }

    /// "480-1020;480-1020;...;;" for storage: one part per weekday, empty when closed.
    pub fn week_to_text(&self) -> String {
        self.week
            .iter()
            .map(|d| d.map(|w| format!("{}-{}", w.start_min, w.end_min)).unwrap_or_default())
            .collect::<Vec<_>>()
            .join(";")
    }

    pub fn week_from_text(text: &str) -> Vec<Option<WorkDay>> {
        let mut week: Vec<Option<WorkDay>> = text
            .split(';')
            .map(|p| {
                let (a, b) = p.split_once('-')?;
                Some(WorkDay { start_min: a.trim().parse().ok()?, end_min: b.trim().parse().ok()? })
            })
            .collect();
        week.resize(7, None);
        week.truncate(7);
        week
    }

    /// Minutes of working time in an ordinary week (no holidays, no clock changes).
    pub fn weekly_minutes(&self) -> i64 {
        self.week.iter().flatten().map(|w| w.end_min as i64 - w.start_min as i64).sum()
    }

    fn tz(&self) -> Tz {
        self.time_zone.parse().unwrap_or(Tz::UTC)
    }

    fn holiday_dates(&self) -> Vec<NaiveDate> {
        self.holidays.iter().filter_map(|h| NaiveDate::parse_from_str(h.trim(), "%Y-%m-%d").ok()).collect()
    }

    /// The working window of one local date, as unix seconds [start, end), if it has one.
    fn window(&self, tz: &Tz, holidays: &[NaiveDate], date: NaiveDate) -> Option<(Ts, Ts)> {
        if holidays.contains(&date) {
            return None;
        }
        let w = self.week.get(date.weekday().num_days_from_monday() as usize).copied().flatten()?;
        let at = |min: u32| local_to_utc(tz, date.and_hms_opt(0, 0, 0)? + Duration::minutes(min as i64));
        let (s, e) = (at(w.start_min)?, at(w.end_min)?);
        (e > s).then_some((s, e))
    }

    /// Business minutes between two moments (whole minutes, rounded down); 0 if `to` is not after `from`.
    pub fn business_minutes(&self, from: Ts, to: Ts) -> i64 {
        self.business_seconds(from, to) / 60
    }

    pub fn business_seconds(&self, from: Ts, to: Ts) -> i64 {
        if to <= from {
            return 0;
        }
        let tz = self.tz();
        let hol = self.holiday_dates();
        // A day's window can start the evening before in UTC terms, so look one day back.
        let first = local_date(&tz, from) - Duration::days(1);
        let last = local_date(&tz, to);
        let mut total = 0;
        let mut d = first;
        while d <= last {
            if let Some((s, e)) = self.window(&tz, &hol, d) {
                let (a, b) = (s.max(from), e.min(to));
                if b > a {
                    total += b - a;
                }
            }
            d += Duration::days(1);
        }
        total
    }

    /// The moment `minutes` of business time after `from` have passed (the SLA deadline).
    /// None when the calendar has no working time in the next ten years.
    pub fn add_business_minutes(&self, from: Ts, minutes: i64) -> Option<Ts> {
        self.add_business_seconds(from, minutes.max(0) * 60)
    }

    pub fn add_business_seconds(&self, from: Ts, seconds: i64) -> Option<Ts> {
        if seconds <= 0 {
            return Some(from);
        }
        let tz = self.tz();
        let hol = self.holiday_dates();
        let mut left = seconds;
        let mut d = local_date(&tz, from) - Duration::days(1);
        for _ in 0..SEARCH_DAYS {
            if let Some((s, e)) = self.window(&tz, &hol, d) {
                let start = s.max(from);
                if e > start {
                    if left <= e - start {
                        return Some(start + left);
                    }
                    left -= e - start;
                }
            }
            d += Duration::days(1);
        }
        None
    }
}

fn local_date(tz: &Tz, ts: Ts) -> NaiveDate {
    tz.timestamp_opt(ts, 0).single().map(|t| t.date_naive()).unwrap_or_default()
}

/// Local wall time to unix seconds. In the autumn overlap the first (earlier) moment is
/// used; a time skipped in spring (02:30 when clocks jump to 03:00) counts as the jump.
fn local_to_utc(tz: &Tz, t: NaiveDateTime) -> Option<Ts> {
    match tz.from_local_datetime(&t) {
        LocalResult::Single(x) => Some(x.timestamp()),
        LocalResult::Ambiguous(a, _) => Some(a.timestamp()),
        LocalResult::None => {
            // Walk forward to the first minute that exists, which is the jump itself.
            (1..=180).find_map(|m| tz.from_local_datetime(&(t + Duration::minutes(m))).earliest()).map(|x| x.timestamp())
        }
    }
}

/// Refusals for a calendar, in plain words.
pub fn validate_calendar(c: &Calendar) -> Result<(), String> {
    crate::validate_name("calendar", &c.name)?;
    if c.time_zone.trim().parse::<Tz>().is_err() {
        return Err(format!("{} is not a time zone this app knows. Use a name like America/New_York or UTC.", c.time_zone.trim()));
    }
    if c.week.len() != 7 {
        return Err("A calendar needs all seven weekdays (closed days included).".into());
    }
    for (i, d) in c.week.iter().enumerate() {
        if let Some(w) = d {
            if w.end_min > 1440 {
                return Err(format!("{} ends after midnight. End it at 24:00 at the latest.", WEEKDAYS[i]));
            }
            if w.start_min >= w.end_min {
                return Err(format!("{} must end after it starts.", WEEKDAYS[i]));
            }
        }
    }
    if c.week.iter().all(|d| d.is_none()) {
        return Err("Open the calendar on at least one day.".into());
    }
    for h in &c.holidays {
        if NaiveDate::parse_from_str(h.trim(), "%Y-%m-%d").is_err() {
            return Err(format!("{h} is not a date. Write holidays as 2026-12-25."));
        }
    }
    Ok(())
}

/// Every time zone name the calendars accept, for a picker.
pub fn time_zone_names() -> Vec<&'static str> {
    chrono_tz::TZ_VARIANTS.iter().map(|z| z.name()).collect()
}

/// "08:00" for 480.
pub fn fmt_clock(min: u32) -> String {
    format!("{:02}:{:02}", min / 60, min % 60)
}

/// "08:00" or "8:00" to 480; "24:00" is the end of the day.
pub fn parse_clock(text: &str) -> Option<u32> {
    let (h, m) = text.trim().split_once(':')?;
    let (h, m): (u32, u32) = (h.parse().ok()?, m.parse().ok()?);
    (m < 60 && (h < 24 || (h == 24 && m == 0))).then_some(h * 60 + m)
}

/// One weekday as a form holds it: open or not, and the times as typed ("08:00").
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DayForm {
    pub open: bool,
    pub start: String,
    pub end: String,
}

impl DayForm {
    pub fn from_day(d: Option<WorkDay>) -> DayForm {
        match d {
            Some(w) => DayForm { open: true, start: fmt_clock(w.start_min), end: fmt_clock(w.end_min) },
            None => DayForm { open: false, start: "09:00".into(), end: "17:00".into() },
        }
    }
}

/// Seven typed days to a week, or the first day's problem in plain words.
pub fn parse_week(days: &[DayForm]) -> Result<Vec<Option<WorkDay>>, String> {
    if days.len() != 7 {
        return Err("A calendar needs all seven weekdays (closed days included).".into());
    }
    days.iter()
        .enumerate()
        .map(|(i, d)| {
            if !d.open {
                return Ok(None);
            }
            let clock = |t: &str, what: &str| {
                parse_clock(t).ok_or_else(|| format!("{}'s {what} time \"{}\" is not a time like 08:00.", WEEKDAYS[i], t.trim()))
            };
            Ok(Some(WorkDay { start_min: clock(&d.start, "start")?, end_min: clock(&d.end, "end")? }))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Unix seconds for a UTC wall time.
    fn utc(y: i32, mo: u32, d: u32, h: u32, mi: u32) -> Ts {
        chrono::Utc.with_ymd_and_hms(y, mo, d, h, mi, 0).unwrap().timestamp()
    }

    fn office(tz: &str, holidays: &[&str]) -> Calendar {
        let day = Some(WorkDay { start_min: 9 * 60, end_min: 17 * 60 });
        Calendar {
            id: 1,
            name: "Office".into(),
            time_zone: tz.into(),
            week: vec![day, day, day, day, day, None, None],
            holidays: holidays.iter().map(|s| s.to_string()).collect(),
            retired: false,
        }
    }

    #[test]
    fn always_is_wall_clock_time() {
        let c = Calendar::always(1, "24/7");
        let a = utc(2026, 12, 11, 16, 0);
        assert_eq!(c.business_minutes(a, a + 3 * 86_400), 3 * 1440);
        assert_eq!(c.add_business_minutes(a, 90), Some(a + 90 * 60));
        assert_eq!(c.weekly_minutes(), 7 * 1440);
    }

    #[test]
    fn nights_are_skipped() {
        let c = office("UTC", &[]);
        // Monday 16:00 to Tuesday 10:00: one hour each side of the night.
        assert_eq!(c.business_minutes(utc(2026, 12, 14, 16, 0), utc(2026, 12, 15, 10, 0)), 120);
        // Wholly inside the night: nothing.
        assert_eq!(c.business_minutes(utc(2026, 12, 14, 18, 0), utc(2026, 12, 15, 8, 0)), 0);
        assert_eq!(c.add_business_minutes(utc(2026, 12, 14, 16, 30), 60), Some(utc(2026, 12, 15, 9, 30)));
    }

    #[test]
    fn weekends_are_skipped() {
        let c = office("UTC", &[]);
        // Friday 2026-12-11 16:00 to Monday 10:00.
        assert_eq!(c.business_minutes(utc(2026, 12, 11, 16, 0), utc(2026, 12, 14, 10, 0)), 120);
        assert_eq!(c.add_business_minutes(utc(2026, 12, 11, 16, 0), 120), Some(utc(2026, 12, 14, 10, 0)));
        // Started on a Saturday: the clock starts Monday 09:00.
        assert_eq!(c.add_business_minutes(utc(2026, 12, 12, 11, 0), 30), Some(utc(2026, 12, 14, 9, 30)));
        assert_eq!(c.weekly_minutes(), 5 * 8 * 60);
    }

    #[test]
    fn holidays_are_skipped() {
        let c = office("UTC", &["2026-12-25", "2026-12-28"]);
        // Thursday 24th 16:00 to Tuesday 29th 10:00: Friday 25th and Monday 28th are holidays.
        assert_eq!(c.business_minutes(utc(2026, 12, 24, 16, 0), utc(2026, 12, 29, 10, 0)), 120);
        assert_eq!(c.add_business_minutes(utc(2026, 12, 24, 16, 0), 61), Some(utc(2026, 12, 29, 9, 1)));
    }

    #[test]
    fn time_zones_are_the_calendars_own() {
        // New York office, 09:00-17:00 local. 2026-12-14 is EST (UTC-5).
        let ny = office("America/New_York", &[]);
        assert_eq!(ny.business_minutes(utc(2026, 12, 14, 13, 0), utc(2026, 12, 14, 15, 0)), 60, "08:00-10:00 local");
        assert_eq!(ny.add_business_minutes(utc(2026, 12, 14, 12, 0), 30), Some(utc(2026, 12, 14, 14, 30)));
        // A Friday evening in New York is already Saturday in UTC; the Friday hour still counts.
        assert_eq!(ny.business_minutes(utc(2026, 12, 11, 21, 0), utc(2026, 12, 12, 2, 0)), 60, "16:00-17:00 Friday local");
        // East of UTC: Port Moresby (UTC+10), 09:00 local Monday is 23:00 Sunday UTC.
        let pom = office("Pacific/Port_Moresby", &[]);
        assert_eq!(pom.add_business_minutes(utc(2026, 12, 13, 20, 0), 60), Some(utc(2026, 12, 14, 0, 0)));
        // A holiday is a local date.
        let ny_hol = office("America/New_York", &["2026-12-14"]);
        assert_eq!(ny_hol.business_minutes(utc(2026, 12, 14, 0, 0), utc(2026, 12, 15, 0, 0)), 0);
    }

    #[test]
    fn clock_changes_make_short_and_long_days() {
        let mut c = Calendar::always(1, "NY all day");
        c.time_zone = "America/New_York".into();
        // 2026-03-08: clocks go forward in New York, a 23-hour day. Local midnight is 05:00 UTC.
        assert_eq!(c.business_minutes(utc(2026, 3, 8, 5, 0), utc(2026, 3, 9, 4, 0)), 23 * 60);
        // 2026-11-01: clocks go back, a 25-hour day. Local midnight is 04:00 UTC.
        assert_eq!(c.business_minutes(utc(2026, 11, 1, 4, 0), utc(2026, 11, 2, 5, 0)), 25 * 60);
        // Office hours across the spring change keep 8 hours a day.
        let ny = office("America/New_York", &[]);
        let week = ny.business_minutes(utc(2026, 3, 2, 5, 0), utc(2026, 3, 16, 4, 0));
        assert_eq!(week, 2 * 5 * 8 * 60);
        // A window starting in the skipped hour (02:30 on the spring day) starts at the jump.
        let mut night = Calendar::always(1, "x");
        night.time_zone = "America/New_York".into();
        night.week = vec![Some(WorkDay { start_min: 150, end_min: 240 }); 7];
        assert_eq!(night.business_minutes(utc(2026, 3, 8, 0, 0), utc(2026, 3, 8, 12, 0)), 60, "03:00-04:00 EDT");
    }

    #[test]
    fn deadline_and_elapsed_agree() {
        for c in [office("UTC", &["2026-12-25"]), office("America/New_York", &[]), office("Asia/Kolkata", &["2026-12-31"])] {
            let start = utc(2026, 12, 18, 19, 47);
            for m in [1, 59, 60, 61, 479, 480, 481, 1000, 2400, 9999] {
                let due = c.add_business_minutes(start, m).unwrap();
                assert_eq!(c.business_minutes(start, due), m, "{} {m}", c.time_zone);
                assert!(c.business_minutes(start, due - 60) < m);
            }
        }
        let c = office("UTC", &[]);
        assert_eq!(c.business_minutes(100, 50), 0, "backwards is nothing");
        assert_eq!(c.add_business_minutes(12345, 0), Some(12345));
    }

    #[test]
    fn a_calendar_with_no_time_never_reaches_a_deadline() {
        let mut c = office("UTC", &[]);
        c.week = vec![None; 7];
        assert_eq!(c.add_business_minutes(0, 1), None);
        assert!(validate_calendar(&c).unwrap_err().contains("at least one day"));
    }

    #[test]
    fn validation_and_text_forms() {
        assert!(validate_calendar(&office("America/New_York", &["2026-12-25"])).is_ok());
        assert!(validate_calendar(&office("Mars/Olympus", &[])).unwrap_err().contains("not a time zone"));
        assert!(validate_calendar(&office("UTC", &["25/12/2026"])).unwrap_err().contains("not a date"));
        let mut c = office("UTC", &[]);
        c.week[2] = Some(WorkDay { start_min: 600, end_min: 600 });
        assert!(validate_calendar(&c).unwrap_err().contains("Wednesday must end after it starts"));
        c.week[2] = Some(WorkDay { start_min: 600, end_min: 1500 });
        assert!(validate_calendar(&c).unwrap_err().contains("Wednesday ends after midnight"));
        c.week.pop();
        assert!(validate_calendar(&c).is_err());
        c.name = " ".into();
        assert!(validate_calendar(&c).unwrap_err().contains("Give the calendar a name"));
        let o = office("UTC", &[]);
        assert_eq!(o.week_to_text(), "540-1020;540-1020;540-1020;540-1020;540-1020;;");
        assert_eq!(Calendar::week_from_text(&o.week_to_text()), o.week);
        assert_eq!(parse_clock("8:30"), Some(510));
        assert_eq!(parse_clock("24:00"), Some(1440));
        assert_eq!(parse_clock("24:01"), None);
        assert_eq!(parse_clock("noon"), None);
        assert_eq!(fmt_clock(510), "08:30");
        // The form: typed times to a week and back.
        let forms: Vec<DayForm> = o.week.iter().map(|d| DayForm::from_day(*d)).collect();
        assert_eq!(forms[0], DayForm { open: true, start: "09:00".into(), end: "17:00".into() });
        assert_eq!(parse_week(&forms).unwrap(), o.week);
        let mut bad = forms.clone();
        bad[1].start = "9am".into();
        assert!(parse_week(&bad).unwrap_err().contains("Tuesday's start time \"9am\""));
        bad[1].open = false;
        assert!(parse_week(&bad).is_ok(), "a closed day's times are ignored");
    }
}
