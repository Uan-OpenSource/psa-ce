//! Calendar arithmetic on the server's "2026-12-29" and "2026-12-29T09:30" (wall clock, no zone).

/// Days since 1970-01-01 of a date in the Gregorian calendar.
pub fn days_of(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468
}

pub fn date_of(days: i64) -> String {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

fn parse(date: &str) -> Option<i64> {
    let mut parts = date.get(..10)?.split('-').map(str::parse::<i64>);
    Some(days_of(parts.next()?.ok()?, parts.next()?.ok()?, parts.next()?.ok()?))
}

/// Minutes since 1970 of "2026-12-29T09:30".
fn minute_of(time: &str) -> Option<i64> {
    let (hour, minute) = time.get(11..)?.split_once(':')?;
    Some(parse(time)? * 1440 + hour.parse::<i64>().ok()? * 60 + minute.parse::<i64>().ok()?)
}

/// From `start` to `end`, never less than a quarter hour.
pub fn minutes_between(start: &str, end: &str) -> i64 {
    minute_of(start).zip(minute_of(end)).map_or(60, |(a, b)| (b - a).max(15))
}

pub fn plus_minutes(time: &str, more: i64) -> String {
    minute_of(time).map_or_else(|| time.to_string(), |m| {
        let m = m + more;
        format!("{}T{:02}:{:02}", date_of(m.div_euclid(1440)), m.rem_euclid(1440) / 60, m.rem_euclid(60))
    })
}

/// `date` moved by `n` days; unchanged when it is not a date.
pub fn add_days(date: &str, n: i64) -> String {
    parse(date).map_or_else(|| date.to_string(), |d| date_of(d + n))
}

/// The Monday of the week `date` is in.
pub fn monday(date: &str) -> String {
    // 1970-01-01 was a Thursday, three days after a Monday.
    parse(date).map_or_else(|| date.to_string(), |d| date_of(d - (d + 3).rem_euclid(7)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days_cross_months_and_years() {
        assert_eq!(add_days("2026-12-31", 1), "2027-01-01");
        assert_eq!(add_days("2028-03-01", -1), "2028-02-29");
        assert_eq!(monday("2026-12-29"), "2026-12-28");
        assert_eq!(monday("2027-01-03"), "2026-12-28");
        assert_eq!(monday("2026-12-28"), "2026-12-28");
        assert_eq!(plus_minutes("2026-12-31T23:30", 60), "2027-01-01T00:30");
        assert_eq!(minutes_between("2026-12-29T23:00", "2026-12-30T01:30"), 150);
    }
}
