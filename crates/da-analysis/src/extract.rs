//! Reads numbers and times out of text, such as x and y from `Point(12.5, -3)`.

use da_core::time::{self, DateOrder};
use da_core::{Values, Words};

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
            && matches!(numbers[..], [x, y] if x.abs() <= 180.0 && y.abs() <= 90.0)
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
    fn knows_places_on_earth() {
        let is = |texts: &[&str]| has_points(&texts.iter().collect());
        assert!(is(&["POINT (-122.3 47.6)", "", "point(1,2)"]));
        assert!(!is(&["Point(500, 2)"]) && !is(&["1, 2"]) && !is(&["", ""]));
    }
}
