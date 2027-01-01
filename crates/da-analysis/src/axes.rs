//! Turns columns into positions along x, y and z, with ticks to read them by.

use std::collections::HashMap;

use da_core::{Values, Words, time};

/// About how many ticks an axis gets.
const TICKS: usize = 6;
/// Most categories that each get a tick.
const MAX_LABELS: usize = 12;
/// Seconds in a day.
const DAY: f64 = 86_400.0;

/// Which part of a date to use. Only [`Part::Whole`] fits other columns.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Part {
    /// All of it.
    #[default]
    Whole,
    /// The time of day, whatever the date.
    Hour,
    /// Monday to Sunday.
    Weekday,
    /// January to December, whatever the year.
    Month,
}

impl Part {
    /// All of them.
    pub const ALL: [Self; 4] = [Self::Whole, Self::Hour, Self::Weekday, Self::Month];

    /// What to call it. Empty for the whole.
    pub fn word(self) -> &'static str {
        match self {
            Self::Whole => "",
            Self::Hour => "hour of day",
            Self::Weekday => "day of week",
            Self::Month => "month of year",
        }
    }

    /// This part of a moment, as shown to people.
    pub fn show(self, seconds: i64) -> String {
        let (numbers, meaning) = time_part(&[Some(seconds)], self);
        let number = numbers.into_iter().flatten().next().unwrap_or_default();
        match meaning {
            Meaning::Labels(labels) => labels[number as usize].clone(),
            Meaning::Hour => format!("{}:{:02}", number as u32, (number.fract() * 60.0) as u32),
            _ => time::format(seconds),
        }
    }
}

/// What the numbers along an axis mean, which decides its ticks.
#[derive(Clone, Debug, PartialEq)]
enum Meaning {
    Number,
    /// Powers of ten are equally far apart. The range is in powers too.
    Log,
    /// Seconds since 1970.
    Time,
    /// Hours since midnight.
    Hour,
    /// Positions in this list.
    Labels(Vec<String>),
}

/// A column as positions along an axis.
#[derive(Clone, Debug, PartialEq)]
pub struct Axis {
    /// Each node's place, from -1 to 1. `None` if it has no value, or one that
    /// can't be shown.
    pub at: Vec<Option<f32>>,
    /// The values at -1 and 1.
    range: (f64, f64),
    meaning: Meaning,
}

impl Axis {
    /// Lay a column out along an axis. `log` makes each power of ten equally
    /// long, which only works for numbers above zero; the rest get no place.
    pub fn new(values: &Values, part: Part, log: bool) -> Self {
        let (numbers, meaning) = match values {
            Values::Number(v) if log => {
                let logs = v.iter().map(|n| n.filter(|n| *n > 0.0).map(f64::log10));
                (logs.collect(), Meaning::Log)
            }
            Values::Number(v) => (v.clone(), Meaning::Number),
            Values::Time(v) => time_part(v, part),
            Values::Text(v) => ranks(v),
        };
        let range = match &meaning {
            // The whole cycle, even if some of it is empty.
            Meaning::Hour => (0.0, 24.0),
            Meaning::Labels(labels) => (0.0, labels.len().max(1) as f64 - 1.0),
            _ => {
                let known = || numbers.iter().flatten().copied();
                let low = known().fold(f64::INFINITY, f64::min);
                let high = known().fold(f64::NEG_INFINITY, f64::max);
                if low <= high { (low, high) } else { (0.0, 0.0) }
            }
        };
        let mut axis = Self {
            at: Vec::new(),
            range,
            meaning,
        };
        axis.at = numbers.iter().map(|n| n.map(|n| axis.place(n))).collect();
        axis
    }

    /// Where a value goes, from -1 to 1. The middle if all values are the same.
    fn place(&self, value: f64) -> f32 {
        let (low, high) = self.range;
        // Halved first, or the widest possible range would overflow.
        let half = high / 2.0 - low / 2.0;
        if half <= 0.0 {
            return 0.0;
        }
        ((value / 2.0 - low / 2.0) / half * 2.0 - 1.0) as f32
    }

    /// How much ground the axis covers, in its own unit.
    pub fn span(&self) -> f64 {
        self.range.1 - self.range.0
    }

    /// The value in the middle.
    pub fn middle(&self) -> f64 {
        self.range.0 / 2.0 + self.range.1 / 2.0
    }

    /// Where other axes cross this one, from -1 to 1: at zero, or at the end nearest to it.
    /// Where zero means nothing, such as for dates and words, that's where it begins.
    pub fn origin(&self) -> f32 {
        let (low, high) = self.range;
        match self.meaning {
            Meaning::Number => self.place(0f64.clamp(low, high)),
            // On a log scale zero is further down than any number.
            _ => self.place(low),
        }
    }

    /// Places worth marking, from -1 to 1, and what to write there.
    pub fn ticks(&self) -> Vec<(f32, String)> {
        let (low, high) = self.range;
        let ticks: Vec<(f64, String)> = match &self.meaning {
            Meaning::Labels(labels) => {
                let step = labels.len().div_ceil(MAX_LABELS).max(1);
                let shown = labels.iter().enumerate().step_by(step);
                shown.map(|(i, l)| (i as f64, l.clone())).collect()
            }
            Meaning::Hour => (0..=4)
                .map(|i| (i as f64 * 6.0, format!("{:02}:00", i * 6)))
                .collect(),
            Meaning::Time => time_ticks(low, high),
            Meaning::Number => number_ticks(low, high),
            Meaning::Log => {
                let step = ((high - low) / TICKS as f64).ceil().max(1.0);
                let powers = steps(low, high, step);
                let ticks: Vec<_> = powers.map(|p| (p, show(10f64.powf(p), 0.0))).collect();
                // Within one power of ten there may be nothing round to mark.
                if ticks.len() > 1 {
                    ticks
                } else {
                    vec![
                        (low, show(10f64.powf(low), 0.0)),
                        (high, show(10f64.powf(high), 0.0)),
                    ]
                }
            }
        };
        let place = |(value, text)| (self.place(value), text);
        ticks.into_iter().map(place).collect()
    }
}

/// Part of each date, and what it means.
fn time_part(times: &[Option<i64>], part: Part) -> (Vec<Option<f64>>, Meaning) {
    let each = |f: fn(i64) -> f64| times.iter().map(|t| t.map(f)).collect();
    let labels = |names: &str| Meaning::Labels(names.split(' ').map(String::from).collect());
    match part {
        Part::Whole => (each(|t| t as f64), Meaning::Time),
        Part::Hour => (
            each(|t| t.rem_euclid(86_400) as f64 / 3_600.0),
            Meaning::Hour,
        ),
        Part::Weekday => {
            // 1970 began on a Thursday, three days after Monday.
            let days = each(|t| (t.div_euclid(86_400) + 3).rem_euclid(7) as f64);
            (days, labels("Mon Tue Wed Thu Fri Sat Sun"))
        }
        Part::Month => (
            each(|t| (time::year_and_month(t).1 - 1) as f64),
            labels("Jan Feb Mar Apr May Jun Jul Aug Sep Oct Nov Dec"),
        ),
    }
}

/// Each word's place in a list with the commonest first.
fn ranks(words: &Words) -> (Vec<Option<f64>>, Meaning) {
    let order = words.commonest();
    let rank: HashMap<&str, usize> = order.iter().map(|o| o.0).zip(0..).collect();
    let places = words.map(|w| rank.get(w).map(|&r| r as f64));
    let labels = order.iter().map(|o| o.0.to_string()).collect();
    (places, Meaning::Labels(labels))
}

/// Multiples of `step` from `low` to `high`.
fn steps(low: f64, high: f64, step: f64) -> impl Iterator<Item = f64> {
    let first = (low / step).ceil();
    let count = ((high / step).floor() - first).clamp(-1.0, 1_000.0) as i64;
    (0..=count).map(move |i| (first + i as f64) * step)
}

/// The nearest 1, 2 or 5 times a power of ten that's at least `size`.
fn round_step(size: f64) -> f64 {
    let power = 10f64.powf(size.log10().floor());
    let choices = [1.0, 2.0, 5.0, 10.0].map(|n| n * power);
    // A whisker of slack for rounding.
    let fits = choices.iter().find(|&&c| c >= size * 0.999_999);
    fits.copied().unwrap_or(10.0 * power)
}

fn number_ticks(low: f64, high: f64) -> Vec<(f64, String)> {
    let span = high - low;
    if span <= 0.0 || !span.is_finite() {
        return vec![(low, show(low, 0.0))];
    }
    let step = round_step(span / TICKS as f64);
    steps(low, high, step).map(|n| (n, show(n, step))).collect()
}

/// Write a number, with only as many decimals as steps of this size need.
pub fn show(number: f64, step: f64) -> String {
    // What would round to nothing is 0, not "-0" or "1.0e-5".
    if step > 0.0 && number.abs() < 10f64.powf(step.log10().floor()) / 2.0 {
        return "0".into();
    }
    if number != 0.0 && !(1e-3..1e7).contains(&number.abs()) {
        return format!("{number:.1e}").replace(".0e", "e");
    }
    if step > 0.0 {
        let decimals = (-step.log10().floor()).clamp(0.0, 6.0) as usize;
        return format!("{number:.decimals$}");
    }
    // Enough for three figures.
    let text = format!("{:.*}", if number.abs() < 10.0 { 3 } else { 0 }, number);
    match text.contains('.') {
        true => text.trim_end_matches('0').trim_end_matches('.').to_string(),
        false => text,
    }
}

/// Ticks at the starts of years, months, days, hours or minutes.
fn time_ticks(low: f64, high: f64) -> Vec<(f64, String)> {
    let span = high - low;
    let whole = |t: f64| (t, time::format(t as i64));
    if span <= 0.0 {
        return vec![whole(low)];
    }
    let (first, last) = (low as i64, high as i64);
    let ((from, month), (to, _)) = (time::year_and_month(first), time::year_and_month(last));
    if span > 3.0 * 365.0 * DAY {
        let step = round_step((span / (365.25 * DAY) / TICKS as f64).max(1.0));
        let years = steps(from as f64, to as f64, step);
        let ticks = years.map(|y| (time::start_of_month(y as i64, 1) as f64, format!("{y}")));
        return ticks.filter(|t| t.0 >= low).collect();
    }
    if span > 90.0 * DAY {
        let months = span / (30.44 * DAY) / TICKS as f64;
        let step = [1, 2, 3, 6, 12].into_iter().find(|&s| s as f64 >= months);
        let step = step.unwrap_or(12);
        // Counted from January, so the steps land on the usual months.
        let start = from * 12 + (month - 1) / step * step;
        let ticks = (0..40).map(|i| start + i * step).map(|m| {
            let t = time::start_of_month(m.div_euclid(12), m.rem_euclid(12) + 1);
            (t as f64, time::format(t)[..7].to_string())
        });
        return ticks.filter(|t| (low..=high).contains(&t.0)).collect();
    }
    let step = if span > 3.0 * DAY {
        round_step((span / DAY / TICKS as f64).max(1.0)) * DAY
    } else {
        let usual = [1, 5, 15, 30, 60, 180, 360, 720, 1_440].map(|m| m as f64 * 60.0);
        let fits = usual.into_iter().find(|&s| s * TICKS as f64 >= span);
        fits.unwrap_or(DAY)
    };
    let ticks: Vec<_> = steps(low, high, step).map(whole).collect();
    if ticks.is_empty() {
        vec![whole(low), whole(high)]
    } else {
        ticks
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parts_of_a_moment_are_shown_in_words() {
        // Thursday the 1st of January 1970, at half past one in the afternoon.
        let time = 13 * 3_600 + 30 * 60;
        assert_eq!(Part::Hour.show(time), "13:30");
        // Next to nothing, compared with the steps between numbers.
        assert_eq!(show(-0.3, 1.8), "0");
        assert_eq!(show(-1e-5, 0.37), "0");
        assert_eq!(show(-0.6, 1.8), "-1");
        assert_eq!(show(2e-9, 1e-9), "2e-9");
        assert_eq!(Part::Weekday.show(time), "Thu");
        assert_eq!(Part::Month.show(time), "Jan");
        assert_eq!(Part::Whole.show(time), time::format(time));
    }

    fn numbers(values: &[f64]) -> Values {
        Values::Number(values.iter().map(|&n| Some(n)).collect())
    }

    fn times(texts: &[&str]) -> Values {
        let read = |t: &&str| time::parse(t, time::DateOrder::MonthFirst);
        Values::Time(texts.iter().map(read).collect())
    }

    fn words(texts: &[&str]) -> Values {
        Values::Text(texts.iter().map(|t| t.to_string()).collect())
    }

    fn labels(axis: &Axis) -> Vec<String> {
        axis.ticks().into_iter().map(|t| t.1).collect()
    }

    #[test]
    fn numbers_fill_the_axis() {
        let axis = Axis::new(&numbers(&[0.0, 5.0, 10.0]), Part::Whole, false);
        assert_eq!(axis.at, [Some(-1.0), Some(0.0), Some(1.0)]);
        assert_eq!(labels(&axis), ["0", "2", "4", "6", "8", "10"]);
        assert_eq!(axis.ticks()[5].0, 1.0);
    }

    #[test]
    fn axes_cross_at_zero_or_near_it() {
        let origin = |values: &[f64], log| Axis::new(&numbers(values), Part::Whole, log).origin();
        assert_eq!(origin(&[-5.0, 15.0], false), -0.5);
        assert_eq!(origin(&[3.0, 9.0], false), -1.0);
        assert_eq!(origin(&[-9.0, -3.0], false), 1.0);
        assert_eq!(origin(&[7.0, 7.0], false), 0.0);
        assert_eq!(origin(&[], false), 0.0);
        assert_eq!(origin(&[0.01, 100.0], true), -1.0);
        let dates = Axis::new(&times(&["1950-01-01", "1990-01-01"]), Part::Whole, false);
        assert_eq!(dates.origin(), -1.0);
        let kinds = Axis::new(&words(&["a", "b"]), Part::Whole, false);
        assert_eq!(kinds.origin(), -1.0);
    }

    #[test]
    fn log_axes_space_powers_evenly() {
        let axis = Axis::new(
            &numbers(&[1.0, 100.0, 10_000.0, 0.0, -5.0]),
            Part::Whole,
            true,
        );
        assert_eq!(axis.at, [Some(-1.0), Some(0.0), Some(1.0), None, None]);
        assert_eq!(labels(&axis), ["1", "10", "100", "1000", "10000"]);
        let narrow = Axis::new(&numbers(&[2.0, 5.0]), Part::Whole, true);
        assert_eq!(labels(&narrow), ["2", "5"]);
    }

    #[test]
    fn categories_go_commonest_first() {
        let axis = Axis::new(&words(&["b", "a", "", "a", "c"]), Part::Whole, false);
        assert_eq!(
            axis.at,
            [Some(0.0), Some(-1.0), None, Some(-1.0), Some(1.0)]
        );
        assert_eq!(labels(&axis), ["a", "b", "c"]);
        let many: Vec<String> = (0..300).map(|i| i.to_string()).collect();
        let axis = Axis::new(&Values::Text(many.into()), Part::Whole, false);
        assert!(axis.ticks().len() <= MAX_LABELS);
    }

    #[test]
    fn parts_of_dates() {
        let t = times(&["2024-01-01 12:00", "2023-12-31", "1969-07-20 18:00"]);
        assert_eq!(
            Axis::new(&t, Part::Hour, false).at,
            [Some(0.0), Some(-1.0), Some(0.5)]
        );
        // A Monday, a Sunday, and a Sunday before 1970.
        assert_eq!(
            Axis::new(&t, Part::Weekday, false).at,
            [Some(-1.0), Some(1.0), Some(1.0)]
        );
        let months = Axis::new(&t, Part::Month, false);
        assert_eq!((months.at[0], months.at[1]), (Some(-1.0), Some(1.0)));
        assert_eq!(months.ticks().len(), 12);
    }

    #[test]
    fn dates_get_ticks_people_would_choose() {
        let ticks = |a, b| labels(&Axis::new(&times(&[a, b]), Part::Whole, false));
        assert_eq!(
            ticks("1906-11-11", "2014-05-08"),
            ["1920", "1940", "1960", "1980", "2000"]
        );
        assert_eq!(
            ticks("2020-02-10", "2021-01-20"),
            [
                "2020-03", "2020-05", "2020-07", "2020-09", "2020-11", "2021-01"
            ]
        );
        assert_eq!(
            ticks("2020-01-01", "2020-01-05"),
            [
                "2020-01-01",
                "2020-01-02",
                "2020-01-03",
                "2020-01-04",
                "2020-01-05"
            ]
        );
        assert_eq!(
            ticks("2020-01-01 10:10", "2020-01-01 11:20")[0],
            "2020-01-01 10:15"
        );
    }

    #[test]
    fn odd_columns_work() {
        for values in [
            numbers(&[]),
            numbers(&[7.0, 7.0]),
            numbers(&[-f64::MAX, f64::MAX]),
            numbers(&[1e-300, 1e300]),
            Values::Number(vec![None]),
            Values::Time(vec![Some(5), None]),
            Values::Time(vec![Some(-4_000_000_000_000), Some(4_000_000_000_000)]),
            words(&["", ""]),
            words(&["only"]),
        ] {
            for part in Part::ALL {
                for log in [false, true] {
                    let axis = Axis::new(&values, part, log);
                    assert!(
                        axis.at.iter().flatten().all(|v| (-1.0..=1.0).contains(v)),
                        "{axis:?}"
                    );
                    let ticks = axis.ticks();
                    assert!(ticks.len() < 50, "{ticks:?}");
                    let inside = |t: &(f32, String)| (-1.001..=1.001).contains(&t.0);
                    let cycle = part == Part::Month || part == Part::Weekday;
                    assert!(cycle || ticks.iter().all(inside), "{ticks:?}");
                }
            }
        }
    }
}
