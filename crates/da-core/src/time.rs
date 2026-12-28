//! Reads and writes dates and times.
//!
//! A time is a number of seconds since the start of 1970. Files rarely say which
//! time zone they mean, so a time without one is kept exactly as written.

/// Seconds in a day.
const DAY: i64 = 86_400;

/// Which comes first in dates like 3/4/2020.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DateOrder {
    /// March 4th, as in the United States.
    MonthFirst,
    /// 3 April, as nearly everywhere else.
    DayFirst,
}

/// The day number of a date, where 1970-01-01 is 0. Howard Hinnant's method:
/// count from March, so that the leap day is the last day of the year.
fn day_number(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let year_of_era = year.rem_euclid(400);
    let day_of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    era * 146_097 + year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year - 719_468
}

/// The year, month and day of a day number: the reverse of [`day_number`].
fn date_of(number: i64) -> (i64, i64, i64) {
    let z = number + 719_468;
    let era = z.div_euclid(146_097);
    let day_of_era = z.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * shifted + 2) / 5 + 1;
    let month = if shifted < 10 {
        shifted + 3
    } else {
        shifted - 9
    };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

/// The year, month (1 to 12) and day of a time.
pub fn date(seconds: i64) -> (i64, i64, i64) {
    date_of(seconds.div_euclid(DAY))
}

/// The year and month (1 to 12) of a time.
pub fn year_and_month(seconds: i64) -> (i64, i64) {
    let (year, month, _) = date_of(seconds.div_euclid(DAY));
    (year, month)
}

/// The time at which a month starts.
pub fn start_of_month(year: i64, month: i64) -> i64 {
    day_number(year, month, 1) * DAY
}

/// A whole number written with only digits, at most `most` of them.
fn digits(text: &str, most: usize) -> Option<i64> {
    let good = !text.is_empty() && text.len() <= most && text.bytes().all(|b| b.is_ascii_digit());
    good.then(|| text.parse().ok())?
}

/// The three parts of a date, and what separates them.
fn split_date(text: &str) -> Option<([&str; 3], char)> {
    let separator = text.chars().find(|c| !c.is_ascii_digit())?;
    let mut parts = text.split(separator);
    let found = [parts.next()?, parts.next()?, parts.next()?];
    let good = matches!(separator, '-' | '/' | '.') && parts.next().is_none();
    good.then_some((found, separator))
}

/// Separate a date from the time after it, if there is one.
fn split_time(text: &str) -> (&str, Option<&str>) {
    match text.split_once(['T', ' ']) {
        Some((date, time)) => (date, Some(time.trim())),
        None => (text, None),
    }
}

/// The order of day and month, if this date makes sense only one way.
pub fn order_of(text: &str) -> Option<DateOrder> {
    let ([a, b, year], '/' | '-') = split_date(split_time(text).0)? else {
        return None;
    };
    if year.len() != 4 {
        return None;
    }
    match (digits(a, 2)?, digits(b, 2)?) {
        (13..=31, 1..=12) => Some(DateOrder::DayFirst),
        (1..=12, 13..=31) => Some(DateOrder::MonthFirst),
        _ => None,
    }
}

/// Whether this is a date whose day and month could be either way around.
pub fn is_ambiguous(text: &str) -> bool {
    parse(text, DateOrder::DayFirst) != parse(text, DateOrder::MonthFirst)
        && order_of(text).is_none()
}

/// Read a date, with or without a time: `2020-03-04`, `2020-03-04T17:30:00Z`,
/// `3/4/2020 5:30 PM`, `4.3.2020`. `order` settles what 3/4/2020 means.
///
/// The year needs four digits: guessing a century would go wrong quietly.
pub fn parse(text: &str, order: DateOrder) -> Option<i64> {
    let (date, time) = split_time(text);
    let ([a, b, c], separator) = split_date(date)?;
    let (year, month, day) = if a.len() == 4 {
        (a, b, c)
    } else if c.len() != 4 {
        return None;
    } else if separator == '.' || order == DateOrder::DayFirst {
        // Dates with dots put the day first everywhere they're used.
        (c, b, a)
    } else {
        (c, a, b)
    };
    let (year, month, day) = (digits(year, 4)?, digits(month, 2)?, digits(day, 2)?);
    let number = day_number(year, month, day);
    // Catches the 30th of February, which would come back as another date.
    if !(1..=12).contains(&month) || date_of(number) != (year, month, day) {
        return None;
    }
    Some(number * DAY + time.map_or(Some(0), time_of_day)?)
}

/// Seconds since midnight, made UTC if a time zone is given.
fn time_of_day(text: &str) -> Option<i64> {
    let upper = text.to_ascii_uppercase();
    let (clock, zone) = if let Some(clock) = upper.strip_suffix("UTC").or(upper.strip_suffix('Z')) {
        (clock, 0)
    } else if let Some(at) = upper.rfind(['+', '-']) {
        let zone = upper[at + 1..].replace(':', "");
        let number = digits(&zone, 4).filter(|_| zone.len() == 4 || zone.len() == 2)?;
        let minutes = if zone.len() == 2 {
            number * 60
        } else {
            number / 100 * 60 + number % 100
        };
        let sign = if upper[at..].starts_with('-') { -1 } else { 1 };
        (&upper[..at], sign * minutes * 60)
    } else {
        (upper.as_str(), 0)
    };
    let clock = clock.trim();
    let (clock, afternoon) = match (clock.strip_suffix("AM"), clock.strip_suffix("PM")) {
        (Some(clock), _) => (clock.trim(), Some(false)),
        (_, Some(clock)) => (clock.trim(), Some(true)),
        _ => (clock, None),
    };
    let mut parts = clock.split(':');
    let mut hour = digits(parts.next()?, 2)?;
    let minute = digits(parts.next()?, 2)?;
    // Fractions of a second are dropped.
    let second = match parts.next() {
        Some(text) => digits(text.split('.').next()?, 2)?,
        None => 0,
    };
    if let Some(afternoon) = afternoon {
        if !(1..=12).contains(&hour) {
            return None;
        }
        hour = hour % 12 + if afternoon { 12 } else { 0 };
    }
    // Some files write midnight at the end of a day as 24:00.
    let valid = hour < 24 || (hour, minute, second) == (24, 0, 0);
    let valid = valid && minute < 60 && second < 60 && parts.next().is_none();
    valid.then_some(hour * 3_600 + minute * 60 + second - zone)
}

/// Write a time as `2020-03-04 17:30`, leaving out a time of midnight, and
/// seconds when they're zero.
pub fn format(seconds: i64) -> String {
    let (year, month, day) = date_of(seconds.div_euclid(DAY));
    let rest = seconds.rem_euclid(DAY);
    let date = format!("{year:04}-{month:02}-{day:02}");
    let (hour, minute, second) = (rest / 3_600, rest / 60 % 60, rest % 60);
    match (rest, second) {
        (0, _) => date,
        (_, 0) => format!("{date} {hour:02}:{minute:02}"),
        _ => format!("{date} {hour:02}:{minute:02}:{second:02}"),
    }
}

/// Write a time in full, as programs do: `2020-03-04T17:30:00Z`.
pub fn time_stamp(seconds: i64) -> String {
    let (year, month, day) = date_of(seconds.div_euclid(DAY));
    let rest = seconds.rem_euclid(DAY);
    let (hour, minute, second) = (rest / 3_600, rest / 60 % 60, rest % 60);
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> Option<String> {
        parse(text, DateOrder::MonthFirst).map(format)
    }

    #[test]
    fn dates_survive_the_round_trip() {
        assert_eq!(day_number(1970, 1, 1), 0);
        assert_eq!(day_number(2000, 3, 1), 11_017);
        for number in (-800_000..800_000).step_by(37) {
            let (y, m, d) = date_of(number);
            assert_eq!(day_number(y, m, d), number);
        }
    }

    #[test]
    fn reads_the_usual_ways_of_writing() {
        for (text, expected) in [
            ("2020-03-04", "2020-03-04"),
            ("2020/3/4", "2020-03-04"),
            ("3/4/2020", "2020-03-04"),
            ("4.3.2020", "2020-03-04"),
            ("10/10/1949 20:30", "1949-10-10 20:30"),
            ("2022-08-29T06:03:07Z", "2022-08-29 06:03:07"),
            ("2022-08-29 06:03:07.123", "2022-08-29 06:03:07"),
            ("2022-08-29T01:00:00+02:00", "2022-08-28 23:00"),
            ("2022-08-29T23:00-0130", "2022-08-30 00:30"),
            ("3/4/2020 5:30 PM", "2020-03-04 17:30"),
            ("3/4/2020 12:05am", "2020-03-04 00:05"),
            ("12/31/1999 24:00", "2000-01-01"),
            ("2024-02-29", "2024-02-29"),
        ] {
            assert_eq!(read(text).as_deref(), Some(expected), "{text}");
        }
    }

    #[test]
    fn time_stamps_survive_the_round_trip() {
        assert_eq!(time_stamp(0), "1970-01-01T00:00:00Z");
        for seconds in [-1, 1_583_343_009, 1_767_225_599] {
            let text = time_stamp(seconds);
            assert_eq!(parse(&text, DateOrder::DayFirst), Some(seconds), "{text}");
        }
    }

    #[test]
    fn refuses_everything_else() {
        for text in [
            "",
            "2020",
            "hello",
            "2023-02-29",
            "2020-13-01",
            "2020-00-10",
            "2020-01-00",
            "13/13/2020",
            "3/4/20",
            "2020-03-04-05",
            "2020-03/04",
            "1.2.3",
            "2020-03-04 25:00",
            "2020-03-04 24:01",
            "2020-03-04 10:60",
            "2020-03-04 13:00 PM",
            "2020-03-04 noon",
            "2020-03-04 10",
            "2020-03-04 10:00+1",
            "٢٠٢٠-03-04",
        ] {
            assert_eq!(read(text), None, "{text}");
        }
    }

    #[test]
    fn works_out_the_order_of_day_and_month() {
        assert_eq!(order_of("31/1/2020"), Some(DateOrder::DayFirst));
        assert_eq!(order_of("1/31/2020 10:00"), Some(DateOrder::MonthFirst));
        assert_eq!(order_of("1/2/2020"), None);
        assert_eq!(order_of("2020-01-31"), None);
        assert!(is_ambiguous("1/2/2020"));
        assert!(!is_ambiguous("2/2/2020") && !is_ambiguous("2020-01-02"));
        let day_first = parse("3/4/2020", DateOrder::DayFirst).map(format);
        assert_eq!(day_first.as_deref(), Some("2020-04-03"));
    }
}
