//! Made-up rows to try things on: whole numbers, fractions and text, all at random and
//! without any links. What to make of them is up to whoever looks.

use crate::graph::Graph;
use crate::hash::purpose;
use crate::network::{Column, Network, Values};
use crate::rng::Pcg32;
use crate::time::{start_of_month, time_stamp};
use crate::words::Words;

/// A stream of random numbers for each column, so that more rows, or another column,
/// leave the rest as it was.
const COLUMN: u64 = purpose("sample column");
/// Most rows that can be asked for.
pub const MOST_ROWS: u32 = 1_000_000;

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
    /// - `int1` to `int3`: whole numbers from -1000 to 1000.
    /// - `float1` to `float3`: -1 to 1, with four decimals.
    /// - `string1`: a colour, as six hexadecimal digits.
    /// - `string2`: eight letters.
    /// - `string3`: a place, like `Point(-122.3321, 47.6062)`. As usual for these, x is the
    ///   longitude and y the latitude.
    /// - `time_stamp`: a moment from 2020 to 2025, like `2022-08-29T06:03:07Z`, as text.
    pub fn generate(&self) -> Result<Network, String> {
        if self.rows == 0 || self.rows > MOST_ROWS {
            return Err(format!("there can be 1 to {MOST_ROWS} rows"));
        }
        let mut columns = Vec::new();
        for i in 1..=3 {
            let whole = self.numbers(i, |rng| within(rng, 1_000) as f64);
            columns.push(column(format!("int{i}"), whole));
        }
        for i in 1..=3 {
            let part = self.numbers(3 + i, |rng| within(rng, 10_000) as f64 / 10_000.0);
            columns.push(column(format!("float{i}"), part));
        }
        let colour = self.texts(7, |rng| format!("{:06x}", rng.below(1 << 24)));
        let letters = self.texts(8, |rng| {
            let letter = |_| char::from(b'a' + rng.below(26) as u8);
            (0..8).map(letter).collect()
        });
        let place = self.texts(9, |rng| {
            let x = within(rng, 1_800_000) as f64 / 10_000.0;
            let y = within(rng, 900_000) as f64 / 10_000.0;
            format!("Point({x:.4}, {y:.4})")
        });
        let first = start_of_month(2020, 1);
        let span = (start_of_month(2026, 1) - first) as u32;
        let moment = self.texts(10, |rng| time_stamp(first + i64::from(rng.below(span))));
        for (name, texts) in [
            ("string1", colour),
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

    /// One column's own random numbers.
    fn stream(&self, column: u64) -> Pcg32 {
        Pcg32::keyed(self.seed, COLUMN, &[column])
    }

    fn numbers(&self, column: u64, make: impl Fn(&mut Pcg32) -> f64) -> Values {
        let mut rng = self.stream(column);
        Values::Number((0..self.rows).map(|_| Some(make(&mut rng))).collect())
    }

    fn texts(&self, column: u64, make: impl Fn(&mut Pcg32) -> String) -> Values {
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
                    let most = if i < 3 { 1_000.0 } else { 1.0 };
                    let known = || numbers.iter().flatten();
                    assert!(known().all(|n| n.abs() <= most), "{}", c.name);
                    // Both ends are in reach.
                    assert!(known().any(|n| *n > most * 0.9) && known().any(|n| *n < -most * 0.9));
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
                        8 => assert!(first.starts_with("Point(") && first.ends_with(')')),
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
    fn same_seed_same_rows() {
        let make = |rows, seed| Sample { rows, seed }.generate().unwrap();
        assert_eq!(make(50, 42), make(50, 42));
        assert_ne!(make(50, 42), make(50, 43));
        // More rows only add to them.
        let (few, more) = (make(50, 42), make(80, 42));
        for (a, b) in few.columns.iter().zip(&more.columns) {
            assert!((0..50).all(|n| a.values.show(n) == b.values.show(n)));
        }
        assert!(Sample { rows: 0, seed: 1 }.generate().is_err());
    }
}
