//! Reads numbers and times out of text, such as x and y from `Point(12.5, -3)`.

use serde::{Deserialize, Serialize};

use da_core::time::{self, DateOrder};
use da_core::{Values, Words};

use crate::place::is_on_earth;

/// Most numbers that are read from one text.
pub const MOST: usize = 8;

/// The numbers in a text, in order. Commas and the like separate them. Codes such as
/// `3f7a` don't count, but a unit may follow, as in `5km`.
pub fn numbers(text: &str) -> Vec<f64> {
    let bytes = text.as_bytes();
    let is = |i: usize, test: fn(&u8) -> bool| bytes.get(i).is_some_and(test);
    let digits = |mut i: usize| {
        while is(i, u8::is_ascii_digit) {
            i += 1;
        }
        i
    };
    let mut found = Vec::new();
    let mut at = 0;
    while at < bytes.len() && found.len() < MOST {
        let start = at;
        let mut end = at;
        if matches!(bytes[end], b'+' | b'-') {
            end += 1;
        }
        let whole = digits(end);
        let mut has_digits = whole > end;
        end = whole;
        if is(end, |b| *b == b'.') && is(end + 1, u8::is_ascii_digit) {
            has_digits = true;
            end = digits(end + 1);
        }
        if !has_digits {
            // Letters and what's attached to them are skipped together, and so is a sign
            // or a point behind them: the 5 in "x-5" isn't negative.
            at += 1;
            if is(start, u8::is_ascii_alphanumeric) {
                while is(at, u8::is_ascii_alphanumeric) {
                    at += 1;
                }
                at += usize::from(is(at, |b| matches!(b, b'-' | b'+' | b'.')));
            }
            continue;
        }
        // Something like "e-7" makes it larger or smaller.
        if is(end, |b| matches!(b, b'e' | b'E')) {
            let sign = usize::from(is(end + 1, |b| matches!(b, b'+' | b'-')));
            let after = digits(end + 1 + sign);
            if after > end + 1 + sign && !is(after, u8::is_ascii_alphanumeric) {
                end = after;
            }
        }
        // What's attached to it: a unit, or the rest of a code.
        let mut rest = end;
        while is(rest, u8::is_ascii_alphanumeric) {
            rest += 1;
        }
        let is_code = bytes[end..rest].iter().any(u8::is_ascii_digit);
        // Rust: cut only next to ASCII characters, so never inside a longer one.
        if let (false, Ok(number)) = (is_code, text[start..end].parse::<f64>())
            && number.is_finite()
        {
            found.push(number);
        }
        at = rest;
        // In "2020-01-02" the line is no minus.
        at += usize::from(is(at, |b| matches!(b, b'-' | b'+')));
    }
    found
}

/// The numbers in every text: first all first ones, then all second ones and so on, as
/// many as any text has.
pub fn columns(texts: &Words) -> Vec<Values> {
    // Texts that repeat are read once.
    let read: Vec<Vec<f64>> = texts.different().iter().map(numbers).collect();
    let most = read.iter().map(Vec::len).max().unwrap_or(0);
    let nth = |i: usize| {
        let places = texts.places().iter();
        Values::Number(places.map(|&p| read[p as usize].get(i).copied()).collect())
    };
    (0..most).map(nth).collect()
}

/// The date and time that each text says. Text that says something else has none.
pub fn times(texts: &Words) -> Values {
    let all = || texts.different().iter();
    // Only a date like 31/1/2020 tells which way around the others are.
    let is_day_first = all().any(|t| time::order_of(t) == Some(DateOrder::DayFirst))
        && !all().any(|t| time::order_of(t) == Some(DateOrder::MonthFirst));
    let order = match is_day_first {
        true => DateOrder::DayFirst,
        false => DateOrder::MonthFirst,
    };
    let read: Vec<Option<i64>> = all().map(|t| time::parse(t.trim(), order)).collect();
    let places = texts.places().iter();
    Values::Time(places.map(|&p| read[p as usize]).collect())
}

/// What to call the numbers from a column with this name, if there are `count` of them.
pub fn titles(name: &str, count: usize) -> Vec<String> {
    let letters = ["x", "y", "z"];
    let title = |i: usize| match count {
        1 => format!("{name} number"),
        2 | 3 => format!("{name} {}", letters[i]),
        _ => format!("{name} {}", i + 1),
    };
    (0..count).map(title).collect()
}

/// What a column can be turned into.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum Convert {
    /// A whole number: the first in a text, or a number rounded.
    Int,
    /// The first number in a text.
    Float,
    /// Two numbers.
    Xy,
    /// Three numbers.
    Xyz,
    /// Red, green and blue, and a color that nodes can have.
    Rgb,
    /// The same, and how opaque it is.
    Rgba,
    /// A date, with or without a time.
    Time,
    /// The year, month, day and so on of a date, each by itself.
    TimeParts,
    /// Text, so that nodes can be colored by it.
    Text,
    /// Every number there is.
    Numbers,
}

impl Convert {
    /// All of them.
    pub const ALL: [Self; 10] = [
        Self::Int,
        Self::Float,
        Self::Xy,
        Self::Xyz,
        Self::Rgb,
        Self::Rgba,
        Self::Time,
        Self::TimeParts,
        Self::Text,
        Self::Numbers,
    ];

    /// What makes sense for these values.
    pub fn choices(values: &Values) -> &'static [Self] {
        use Convert::*;
        match values {
            Values::Text(_) => &[Int, Float, Xy, Xyz, Rgb, Rgba, Time, TimeParts, Numbers],
            Values::Number(_) => &[Int, Text, Time, TimeParts],
            Values::Time(_) => &[TimeParts, Text],
        }
    }

    /// What to call it.
    pub fn title(self) -> &'static str {
        match self {
            Self::Int => "INT",
            Self::Float => "FLOAT",
            Self::Xy => "XY",
            Self::Xyz => "XYZ",
            Self::Rgb => "RGB",
            Self::Rgba => "RGBA",
            Self::Time => "TIME",
            Self::TimeParts => "TIME PARTS",
            Self::Text => "TEXT",
            Self::Numbers => "all numbers",
        }
    }

    /// The new columns, and what they're called, from one with this name. Empty if there's
    /// nothing like that in it.
    pub fn read(self, name: &str, values: &Values) -> Vec<(String, Values)> {
        if !Self::choices(values).contains(&self) {
            return Vec::new();
        }
        let titled = |title: &str, values| vec![(format!("{name} {title}"), values)];
        let first = |change: fn(f64) -> f64| {
            let numbers = match values {
                Values::Number(numbers) => numbers.clone(),
                Values::Text(texts) => match columns(texts).into_iter().next() {
                    Some(Values::Number(numbers)) => numbers,
                    _ => Vec::new(),
                },
                Values::Time(_) => Vec::new(),
            };
            Values::Number(numbers.into_iter().map(|n| n.map(change)).collect())
        };
        // The first few numbers, if any text has that many.
        let several = |count: usize| match values {
            Values::Text(texts) => {
                let mut found = columns(texts);
                found.truncate(count);
                let is_enough = found.len() == count;
                let titles = titles(name, count).into_iter();
                titles.zip(found).filter(|_| is_enough).collect()
            }
            _ => Vec::new(),
        };
        let found = match (self, values) {
            (Self::Int, _) => titled("int", first(f64::round)),
            (Self::Float, _) => titled("float", first(|n| n)),
            (Self::Xy, _) => several(2),
            (Self::Xyz, _) => several(3),
            (Self::Rgb, Values::Text(texts)) => colors(name, texts, 3),
            (Self::Rgba, Values::Text(texts)) => colors(name, texts, 4),
            (Self::Time, Values::Text(texts)) => titled("time", times(texts)),
            (Self::Time, Values::Number(numbers)) => {
                // Seconds since 1970 have 10 digits these days, and milliseconds 13.
                let read = |n: f64| if n.abs() >= 1e11 { n / 1e3 } else { n };
                let read = |n: &Option<f64>| {
                    let seconds = n.map(read).filter(|n| n.abs() < MOST_SECONDS);
                    seconds.map(|n| n.floor() as i64)
                };
                titled("time", Values::Time(numbers.iter().map(read).collect()))
            }
            (Self::TimeParts, Values::Time(times)) => time_parts(name, times),
            (Self::TimeParts, _) => {
                // The whole time as well, or it'd take another tool to have both.
                let mut found = Self::Time.read(name, values);
                if let Some((_, Values::Time(times))) = found.first() {
                    let parts = time_parts(name, times);
                    found.extend(parts);
                }
                found
            }
            (Self::Text, Values::Number(all)) => titled("text", as_text(values, all.len())),
            (Self::Text, Values::Time(all)) => titled("text", as_text(values, all.len())),
            (Self::Numbers, Values::Text(texts)) => {
                let found = columns(texts);
                titles(name, found.len()).into_iter().zip(found).collect()
            }
            _ => Vec::new(),
        };
        let is_known = |values: &Values| match values {
            Values::Text(texts) => texts.different().iter().any(|t| !t.is_empty()),
            Values::Number(all) => all.iter().any(Option::is_some),
            Values::Time(all) => all.iter().any(Option::is_some),
        };
        match found.iter().any(|(_, values)| is_known(values)) {
            true => found,
            false => Vec::new(),
        }
    }
}

/// Numbers further from 1970 than this aren't taken for a time: it's the year 5138.
const MOST_SECONDS: f64 = 1e11;

/// The days of the week, from the one that 1970 began with.
const DAYS: [&str; 7] = ["Thu", "Fri", "Sat", "Sun", "Mon", "Tue", "Wed"];

/// What a part of a time is called, and how to get it.
type Part = (&'static str, fn(i64) -> i64);

/// The parts of every time as columns of their own. Without hours, minutes and seconds if
/// there are only dates.
fn time_parts(name: &str, times: &[Option<i64>]) -> Vec<(String, Values)> {
    const PARTS: [Part; 6] = [
        ("year", |t| time::date(t).0),
        ("month", |t| time::date(t).1),
        ("day", |t| time::date(t).2),
        ("hour", |t| t.rem_euclid(86_400) / 3_600),
        ("minute", |t| t.rem_euclid(3_600) / 60),
        ("second", |t| t.rem_euclid(60)),
    ];
    let has_hours = times.iter().flatten().any(|t| t.rem_euclid(86_400) != 0);
    let part = |&(title, of): &Part| {
        let numbers = times.iter().map(|t| t.map(|t| of(t) as f64));
        (format!("{name} {title}"), Values::Number(numbers.collect()))
    };
    let count = if has_hours { PARTS.len() } else { 3 };
    let mut found: Vec<(String, Values)> = PARTS[..count].iter().map(part).collect();
    let weekday = |t: &Option<i64>| {
        t.map_or("", |t| DAYS[t.div_euclid(86_400).rem_euclid(7) as usize])
            .to_string()
    };
    let weekdays: Vec<String> = times.iter().map(weekday).collect();
    found.insert(
        3,
        (format!("{name} weekday"), Values::Text(weekdays.into())),
    );
    found
}

/// Values as they're shown.
fn as_text(values: &Values, count: usize) -> Values {
    let all: Vec<String> = (0..count as u32).map(|n| values.show(n)).collect();
    Values::Text(all.into())
}

/// Red, green and blue as columns, how opaque it is if `parts` is 4, and the color as six
/// hexadecimal digits, which nodes can be colored by.
fn colors(name: &str, texts: &Words, parts: usize) -> Vec<(String, Values)> {
    let read: Vec<Option<Vec<f64>>> = texts
        .different()
        .iter()
        .map(|text| {
            let mut found = hexadecimal(text).unwrap_or_else(|| numbers(text));
            if parts == 4 && found.len() == 3 && hexadecimal(text).is_some() {
                // Six digits don't say how opaque it is, which means entirely.
                found.push(255.0);
            }
            (found.len() >= parts).then(|| found[..parts].to_vec())
        })
        .collect();
    // Some write them from 0 to 1 instead of 255.
    let most = read.iter().flatten().flat_map(|c| &c[..3]);
    let scale = match most.copied().fold(0.0, f64::max) <= 1.0 {
        true => 255.0,
        false => 1.0,
    };
    let written: Vec<String> = read
        .iter()
        .map(|color| match color {
            // Rust: `as u8` keeps within 0 and 255.
            Some(c) => c[..3]
                .iter()
                .map(|part| format!("{:02x}", (part * scale).round() as u8))
                .collect(),
            None => String::new(),
        })
        .collect();
    let places = || texts.places().iter().map(|&p| p as usize);
    let part = |i: usize| {
        let values = places().map(|p| read[p].as_ref().map(|c| c[i]));
        (
            format!("{name} {}", ["r", "g", "b", "a"][i]),
            Values::Number(values.collect()),
        )
    };
    let mut found: Vec<(String, Values)> = (0..parts).map(part).collect();
    let written: Vec<String> = places().map(|p| written[p].clone()).collect();
    found.push((format!("{name} color"), Values::Text(written.into())));
    found
}

/// Red, green, blue and perhaps how opaque it is, from something like `#ff8000`.
fn hexadecimal(text: &str) -> Option<Vec<f64>> {
    let digits = text.trim().trim_start_matches('#');
    let is_hexadecimal = digits.bytes().all(|b| b.is_ascii_hexdigit());
    if !is_hexadecimal || !matches!(digits.len(), 6 | 8) {
        return None;
    }
    let part = |i: usize| u8::from_str_radix(&digits[i..i + 2], 16).ok();
    let parts = (0..digits.len()).step_by(2).map(part);
    parts.map(|p| p.map(f64::from)).collect()
}

/// Whether a column has places on Earth, as `Point(longitude, latitude)`.
pub fn has_points(texts: &Words) -> bool {
    let mut known = texts
        .different()
        .iter()
        .filter(|t| !t.is_empty())
        .peekable();
    let is_point = |text: &str| {
        let start = text.trim_start().get(..5);
        let numbers = numbers(text);
        start.is_some_and(|s| s.eq_ignore_ascii_case("point"))
            && matches!(numbers[..], [x, y] if is_on_earth(y, x))
    };
    known.peek().is_some() && known.all(is_point)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_numbers() {
        let cases: [(&str, &[f64]); 14] = [
            ("Point(12.5, -3)", &[12.5, -3.0]),
            ("POINT (-122.3 47.6)", &[-122.3, 47.6]),
            ("(1,2,3)", &[1.0, 2.0, 3.0]),
            ("5km", &[5.0]),
            ("x=.5; y=+2", &[0.5, 2.0]),
            ("1.5e-3 2E2", &[0.0015, 200.0]),
            ("2020-01-02", &[2020.0, 1.0, 2.0]),
            ("3f7a00 b52c 0045e1f", &[]),
            ("room-5", &[5.0]),
            ("v2.10", &[10.0]),
            ("1e999", &[]),
            ("47°36′ 日本7", &[47.0, 36.0, 7.0]),
            ("- . -. e5", &[]),
            ("", &[]),
        ];
        for (text, expected) in cases {
            assert_eq!(numbers(text), expected, "{text}");
        }
        assert_eq!(numbers(&"1 ".repeat(50)).len(), MOST);
    }

    #[test]
    fn makes_columns() {
        let texts: Words = ["Point(1, 2)", "", "Point(3, 4)", "Point(1, 2)", "7"]
            .iter()
            .collect();
        let some = |all: [Option<i32>; 5]| Values::Number(all.map(|n| n.map(f64::from)).into());
        assert_eq!(
            columns(&texts),
            [
                some([Some(1), None, Some(3), Some(1), Some(7)]),
                some([Some(2), None, Some(4), Some(2), None]),
            ]
        );
        assert_eq!(titles("at", 2), ["at x", "at y"]);
        assert_eq!(titles("at", 1), ["at number"]);
        assert_eq!(titles("at", 4)[3], "at 4");
    }

    #[test]
    fn reads_times() {
        let read = |texts: &[&str]| {
            let values = times(&texts.iter().collect());
            (0..texts.len() as u32)
                .map(|n| values.show(n))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            read(&["2022-08-29T06:03:07Z", "", "soon", " 2020-01-02 "]),
            ["2022-08-29 06:03:07", "", "", "2020-01-02"]
        );
        // One date that only makes sense one way decides about the others.
        assert_eq!(read(&["3/4/2020", "31/1/2020"])[0], "2020-04-03");
        assert_eq!(read(&["3/4/2020"])[0], "2020-03-04");
    }

    #[test]
    fn converts_columns() {
        let text = |texts: &[&str]| Values::Text(texts.iter().collect());
        // The new columns, with the values of the first two rows.
        let read = |how: Convert, values: &Values| -> Vec<String> {
            let line = |(name, values): (String, Values)| {
                format!("{name}: {}, {}", values.show(0), values.show(1))
            };
            how.read("a", values).into_iter().map(line).collect()
        };
        use Convert::*;
        let points = text(&["Point(1.5, -2)", ""]);
        assert_eq!(read(Xy, &points), ["a x: 1.5, ", "a y: -2, "]);
        assert!(read(Xyz, &points).is_empty(), "there's no z");
        assert_eq!(read(Int, &points), ["a int: 2, "]);
        assert_eq!(read(Float, &points), ["a float: 1.5, "]);
        assert_eq!(read(Xyz, &text(&["1 2 3 4", "5"])).len(), 3);

        let color = ["a r: 255, 10", "a g: 128, 20", "a b: 0, 30"];
        let rgb = read(Rgb, &text(&["#ff8000", "rgb(10, 20, 30)"]));
        assert_eq!(rgb[..3], color);
        assert_eq!(rgb[3], "a color: ff8000, 0a141e");
        let rgba = read(Rgba, &text(&["ff800080", "rgba(0, 0, 255, 0.5)"]));
        assert_eq!(rgba[3..], ["a a: 128, 0.5", "a color: ff8000, 0000ff"]);
        let opaque = read(Rgba, &text(&["ff8000", "ff800000"]));
        assert_eq!(opaque[3], "a a: 255, 0");
        let small = read(Rgb, &text(&["1, 0.5, 0", "x"]));
        assert_eq!(small[3], "a color: ff8000, ");

        let numbers = Values::Number(vec![Some(0.0), Some(1_700_000_000_000.0)]);
        assert_eq!(
            read(Time, &numbers),
            ["a time: 1970-01-01, 2023-11-14 22:13:20"]
        );
        let whole = "a time: 2020-03-04 17:30:09, ";
        let date = [
            "a year: 2020, ",
            "a month: 3, ",
            "a day: 4, ",
            "a weekday: Wed, ",
        ];
        let rest = ["a hour: 17, ", "a minute: 30, ", "a second: 9, "];
        let parts = read(TimeParts, &text(&["2020-03-04T17:30:09Z", "soon"]));
        assert_eq!(parts, [&[whole][..], &date, &rest].concat());
        // Dates alone have no hours, and those before 1970 count too.
        let days = Values::Time(vec![Some(-86_400), None]);
        let expected = [
            "a year: 1969, ",
            "a month: 12, ",
            "a day: 31, ",
            "a weekday: Wed, ",
        ];
        assert_eq!(read(TimeParts, &days), expected);
        assert!(read(TimeParts, &text(&["soon", ""])).is_empty());
        let halves = Values::Number(vec![Some(1.5), None]);
        assert_eq!(read(Int, &halves), ["a int: 2, "]);
        assert_eq!(read(Text, &halves), ["a text: 1.5, "]);
        // Nothing like that in it, or no sense in it.
        assert!(read(Rgb, &text(&["red", ""])).is_empty());
        assert!(read(Time, &text(&["soon", ""])).is_empty());
        assert!(read(Xy, &halves).is_empty());
        assert!(read(Text, &points).is_empty());
    }

    #[test]
    fn knows_places_on_earth() {
        let is = |texts: &[&str]| has_points(&texts.iter().collect());
        assert!(is(&["POINT (-122.3 47.6)", "", "point(1,2)"]));
        assert!(!is(&["Point(500, 2)"]) && !is(&["1, 2"]) && !is(&["", ""]));
    }
}
