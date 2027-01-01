//! Made-up rows to try things on: whole numbers, fractions and text, all at random and
//! without any links. One column names other rows, to make links by.

use crate::graph::Graph;
use crate::hash::purpose;
use crate::network::{Column, Network, Values};
use crate::rng::Pcg32;
use crate::time::{start_of_month, time_stamp};
use crate::words::Words;

/// A stream of random numbers for each column, so that more rows, or another column,
/// leave the rest as it was. Only `int1` goes by how many rows there are.
const COLUMN: u64 = purpose("sample column");
/// Most rows that can be asked for.
pub const MOST_ROWS: u32 = 1_000_000;

/// Where the bursts' own random numbers begin.
const BURST: u32 = 11;
/// The stream for the z of points.
const DEPTH: u64 = 12;
/// After this many rows, there are new bursts.
const ROWS_PER_BURST: u32 = 2_000;

/// Rows that happen shortly after each other.
struct Burst {
    /// How long one lasts at most.
    seconds: u32,
    /// How many there are.
    count: u32,
    /// The share of rows in all of these together.
    percent: u32,
}

#[rustfmt::skip]
const BURSTS: [Burst; 6] = [
    // At exactly the same moment: about four rows in each.
    Burst { seconds: 0, count: 10, percent: 2 },
    // The rest have about forty.
    Burst { seconds: 60, count: 5, percent: 10 },
    Burst { seconds: 600, count: 5, percent: 10 },
    Burst { seconds: 3_600, count: 5, percent: 10 },
    Burst { seconds: 86_400, count: 5, percent: 10 },
    Burst { seconds: 604_800, count: 5, percent: 10 },
];

/// How many rows to make up.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sample {
    /// How many rows.
    pub rows: u32,
    /// The same seed always gives the same rows.
    pub seed: u64,
}

impl Default for Sample {
    fn default() -> Self {
        Self {
            rows: 2_000,
            seed: 42,
        }
    }
}

impl Sample {
    /// Make up the rows. Their names are numbers from 1. Then come:
    ///
    /// - `int1`: a whole number from 0 to the number of rows, so nearly always the name of
    ///   some row. 0 is none.
    /// - `int2`: one from -1000 to 1000.
    /// - `int3`: any that fits in 32 bits, so up to about 2.1 billion either way.
    /// - `float1` to `float3`: -1 to 1, with four decimals.
    /// - `string1`: a color, as six hexadecimal digits.
    /// - `string2`: eight letters.
    /// - `string3`: a point, like `Point(-122.3321, 47.6062, 81.5043)`. x and z are from -180 to
    ///   180, and y from -90 to 90, so x and y can be a longitude and latitude.
    /// - `time_stamp`: a moment from 2020 to 2025, like `2022-08-29T06:03:07Z`, as text.
    ///   About half are in bursts: many within a minute, an hour or a week, and a few at
    ///   exactly the same moment.
    pub fn generate(&self) -> Result<Network, String> {
        if self.rows == 0 || self.rows > MOST_ROWS {
            return Err(format!("there can be 1 to {MOST_ROWS} rows"));
        }
        let mut columns = Vec::new();
        let int1 = self.numbers(1, |rng| f64::from(rng.below(self.rows + 1)));
        let int2 = self.numbers(2, |rng| within(rng, 1_000) as f64);
        // Rust: `as i32` keeps the bits, so the upper half of `u32` becomes negative.
        let int3 = self.numbers(3, |rng| f64::from(rng.next_u32() as i32));
        for (name, whole) in [("int1", int1), ("int2", int2), ("int3", int3)] {
            columns.push(column(name.into(), whole));
        }
        for i in 1..=3 {
            let part = self.numbers(3 + i, |rng| within(rng, 10_000) as f64 / 10_000.0);
            columns.push(column(format!("float{i}"), part));
        }
        let color = self.texts(7, |rng| format!("{:06x}", rng.below(1 << 24)));
        let letters = self.texts(8, |rng| {
            let letter = |_| char::from(b'a' + rng.below(26) as u8);
            (0..8).map(letter).collect()
        });
        // From a stream of its own, so x and y are what they were before there was a z.
        let mut depths = self.stream(DEPTH);
        let place = self.texts(9, |rng| {
            let x = within(rng, 1_800_000) as f64 / 10_000.0;
            let y = within(rng, 900_000) as f64 / 10_000.0;
            let z = within(&mut depths, 1_800_000) as f64 / 10_000.0;
            format!("Point({x:.4}, {y:.4}, {z:.4})")
        });
        let moment = self.moments();
        for (name, texts) in [
            ("string1", color),
            ("string2", letters),
            ("string3", place),
            ("time_stamp", moment),
        ] {
            columns.push(column(name.into(), texts));
        }
        let graph = Graph::new(self.rows, vec![]).map_err(|e| e.to_string())?;
        let names = (1..=self.rows).map(|n| n.to_string()).collect();
        Network::new(graph, names, vec![], columns)
    }

    /// Moments, of which some come in bursts.
    fn moments(&self) -> Values {
        let first = start_of_month(2020, 1);
        let all = (start_of_month(2026, 1) - first) as u32;
        let mut rng = self.stream(10);
        let mut make = |row: u32| {
            let choice = rng.below(100);
            let (which, place) = (rng.next_u32(), rng.next_u32());
            let mut end = 0;
            let burst = BURSTS.iter().find(|burst| {
                end += burst.percent;
                choice < end
            });
            let Some(burst) = burst else {
                return time_stamp(first + i64::from(place % all));
            };
            // Later rows have bursts of their own, so that these don't get ever larger.
            let key = [
                BURST,
                burst.seconds,
                row / ROWS_PER_BURST,
                which % burst.count,
            ];
            let mut start = Pcg32::keyed(self.seed, COLUMN, &key.map(u64::from));
            let start = start.below(all - burst.seconds);
            time_stamp(first + i64::from(start + place % (burst.seconds + 1)))
        };
        Values::Text((0..self.rows).map(&mut make).collect::<Words>())
    }

    /// One column's own random numbers.
    fn stream(&self, column: u64) -> Pcg32 {
        Pcg32::keyed(self.seed, COLUMN, &[column])
    }

    fn numbers(&self, column: u64, make: impl Fn(&mut Pcg32) -> f64) -> Values {
        let mut rng = self.stream(column);
        Values::Number((0..self.rows).map(|_| Some(make(&mut rng))).collect())
    }

    fn texts(&self, column: u64, mut make: impl FnMut(&mut Pcg32) -> String) -> Values {
        let mut rng = self.stream(column);
        Values::Text((0..self.rows).map(|_| make(&mut rng)).collect::<Words>())
    }
}

fn column(name: String, values: Values) -> Column {
    Column { name, values }
}

/// A whole number from `-most` to `most`.
fn within(rng: &mut Pcg32, most: u32) -> i64 {
    i64::from(rng.below(2 * most + 1)) - i64::from(most)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn makes_every_column_as_described() {
        let made = Sample::default().generate().unwrap();
        let names: Vec<&str> = made.columns.iter().map(|c| c.name.as_str()).collect();
        let expected = "int1 int2 int3 float1 float2 float3 string1 string2 string3 time_stamp";
        assert_eq!(names, expected.split(' ').collect::<Vec<_>>());
        assert!(made.graph.links().is_empty());
        assert_eq!((made.names.len(), made.names[0].as_str()), (2_000, "1"));
        for (i, c) in made.columns.iter().enumerate() {
            match &c.values {
                Values::Number(numbers) => {
                    let (least, most) = match i {
                        0 => (0.0, 2_000.0),
                        1 => (-1_000.0, 1_000.0),
                        2 => (f64::from(i32::MIN), f64::from(i32::MAX)),
                        _ => (-1.0, 1.0),
                    };
                    let known = || numbers.iter().flatten();
                    assert!(known().all(|n| (least..=most).contains(n)), "{}", c.name);
                    // Both ends are in reach.
                    assert!(
                        known().any(|n| *n > most - (most - least) * 0.1)
                            && known().any(|n| *n < least + (most - least) * 0.1)
                    );
                }
                Values::Text(texts) => {
                    let first = &texts[0];
                    match i {
                        6 => {
                            assert!(texts.iter().all(|t| {
                                t.len() == 6 && t.chars().all(|c| c.is_ascii_hexdigit())
                            }))
                        }
                        7 => assert!(texts.iter().all(|t| {
                            t.len() == 8 && t.chars().all(|c| c.is_ascii_lowercase())
                        })),
                        8 => assert!(
                            first.starts_with("Point(")
                                && first.ends_with(')')
                                && texts.iter().all(|t| t.split(", ").count() == 3)
                        ),
                        _ => assert!(texts.iter().all(|t| {
                            t.len() == 20 && ("2020-01-01".."2026-01-01").contains(&t)
                        })),
                    }
                }
                Values::Time(_) => panic!("there are no dates"),
            }
        }
    }

    #[test]
    fn some_moments_come_in_bursts() {
        use crate::time::{DateOrder, parse};
        let made = Sample::default().generate().unwrap();
        let Values::Text(texts) = &made.columns[9].values else {
            panic!("they're text");
        };
        let read = |t: &str| parse(t, DateOrder::DayFirst).unwrap();
        let mut times: Vec<i64> = texts.iter().map(read).collect();
        times.sort_unstable();
        // How many moments have at least this many rows in the time after them.
        let busy = |seconds: i64, rows: usize| {
            let windows = times.windows(rows);
            windows.filter(|w| w[rows - 1] - w[0] <= seconds).count()
        };
        assert!(busy(0, 3) >= 5, "some are equal");
        for (seconds, rows) in [
            (60, 20),
            (600, 20),
            (3_600, 20),
            (86_400, 20),
            (604_800, 25),
        ] {
            assert!(busy(seconds, rows) >= 5, "{seconds}");
        }
        // The rest are spread out over all years.
        let years = (2020..2026).map(|y| start_of_month(y, 1));
        for year in years {
            let count = times
                .iter()
                .filter(|t| (year..year + 31_536_000).contains(t));
            assert!(count.count() > 100);
        }
    }

    #[test]
    fn same_seed_same_rows() {
        let make = |rows, seed| Sample { rows, seed }.generate().unwrap();
        assert_eq!(make(50, 42), make(50, 42));
        assert_ne!(make(50, 42), make(50, 43));
        // More rows only add to them, except that `int1` can name those too.
        let (few, more) = (make(50, 42), make(80, 42));
        for (a, b) in few.columns.iter().zip(&more.columns).skip(1) {
            assert!((0..50).all(|n| a.values.show(n) == b.values.show(n)));
        }
        assert!(Sample { rows: 0, seed: 1 }.generate().is_err());
    }
}
