//! Finds nodes with similar details, to connect nodes that have no links.

use da_core::{Network, Summary, Values};

use crate::place::is_on_earth;

const HOUR: f64 = 3_600.0;
/// Kilometers in a mile.
pub const MILE: f64 = 1.609_344;
/// Coordinates count as the same place within this many kilometers at first.
const NEARBY: f64 = 50.0;
/// Mean radius of the Earth, in kilometers.
pub(crate) const EARTH: f64 = 6_371.0;

/// Where a detail comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// One column.
    Column(usize),
    /// Two columns that make up a place on Earth.
    Place {
        /// The column of latitudes.
        latitude: usize,
        /// The column of longitudes.
        longitude: usize,
    },
}

/// What a [`Field::within`] is measured in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unit {
    /// Nothing: words are the same or they aren't.
    Words,
    /// Whatever the column's numbers are in.
    Number,
    /// Seconds.
    Seconds,
    /// Kilometers.
    Kilometers,
}

/// A detail that nodes can have in common.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Field {
    /// Where it comes from.
    pub source: Source,
    /// What `within` is measured in.
    pub unit: Unit,
    /// How far apart two values may be and still match. 0 for only equal ones.
    pub within: f64,
}

/// A node that has something in common with another.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Alike {
    /// The node.
    pub node: u32,
    /// How much it says that these match, in bits: sharing something rare says
    /// more than sharing something common, and every shared detail adds to it.
    pub score: f32,
    /// The rarest detail they share, as a place in the list given to [`combine`].
    pub field: usize,
}

/// The details worth comparing, each with a sensible idea of "similar".
/// Coordinates count as one detail.
pub fn fields(network: &Network, summaries: &[Summary]) -> Vec<Field> {
    let coordinates = network.coordinates();
    let mut fields = Vec::new();
    for (i, (column, summary)) in network.columns.iter().zip(summaries).enumerate() {
        if let Some((latitude, longitude)) = coordinates {
            if i == latitude {
                fields.push(Field {
                    source: Source::Place {
                        latitude,
                        longitude,
                    },
                    unit: Unit::Kilometers,
                    within: NEARBY,
                });
            }
            if i == latitude || i == longitude {
                continue;
            }
        }
        let (unit, within) = match &column.values {
            Values::Text(_) => (Unit::Words, 0.0),
            Values::Number(values) => (Unit::Number, usual_gap(values, summary)),
            Values::Time(values) => {
                // Dates without a time of day match on the day itself.
                let has_clock = values.iter().flatten().any(|t| t.rem_euclid(86_400) != 0);
                (Unit::Seconds, if has_clock { HOUR } else { 0.0 })
            }
        };
        fields.push(Field {
            source: Source::Column(i),
            unit,
            within,
        });
    }
    fields
}

/// How close numbers should be to match: equal if they repeat a lot, otherwise
/// about a hundredth of the range that the middle half of them covers.
fn usual_gap(values: &[Option<f64>], summary: &Summary) -> f64 {
    if summary.distinct * 2 <= summary.known {
        return 0.0;
    }
    let mut known: Vec<f64> = values.iter().flatten().copied().collect();
    known.sort_unstable_by(f64::total_cmp);
    let at = |quarter: usize| known.get(known.len() * quarter / 4).copied();
    let (Some(low), Some(high)) = (at(1), at(3)) else {
        return 0.0;
    };
    let gap = (high - low) / 100.0;
    if gap <= 0.0 || !gap.is_finite() {
        return 0.0;
    }
    // One figure is enough: 0.0372 would only look precise.
    let power = 10f64.powf(gap.log10().floor());
    let rounded = (gap / power).round() * power;
    if rounded.is_finite() { rounded } else { 0.0 }
}

impl Field {
    /// The other nodes whose value matches this node's, in order. `None` if this
    /// node has no value to compare.
    pub fn matches(&self, network: &Network, node: u32) -> Option<Vec<u32>> {
        let me = node as usize;
        let within = self.within;
        // Rust: `impl Fn` lets each kind of value pass its own test, compiled
        // into its own fast loop.
        fn others(count: usize, me: usize, is_match: impl Fn(usize) -> bool) -> Vec<u32> {
            let all = (0..count).filter(|&n| n != me && is_match(n));
            all.map(|n| n as u32).collect()
        }
        match self.source {
            Source::Column(column) => match &network.columns.get(column)?.values {
                Values::Text(v) => {
                    let mine = v[me].trim();
                    if mine.is_empty() {
                        return None;
                    }
                    let same = v.map(|text| is_same_text(mine, text.trim()));
                    Some(others(v.len(), me, |n| same[n]))
                }
                Values::Number(v) => {
                    let mine = v[me]?;
                    let near = |x: f64| x == mine || (x - mine).abs() <= within;
                    Some(others(v.len(), me, |n| v[n].is_some_and(near)))
                }
                Values::Time(v) => {
                    let mine = v[me]?;
                    let near = |x: i64| (x as f64 - mine as f64).abs() <= within;
                    Some(others(v.len(), me, |n| v[n].is_some_and(near)))
                }
            },
            Source::Place {
                latitude,
                longitude,
            } => {
                let number = |column: usize| match &network.columns.get(column)?.values {
                    Values::Number(v) => Some(v),
                    _ => None,
                };
                let (lat, lon) = (number(latitude)?, number(longitude)?);
                let place = |n: usize| {
                    let place = lat[n].zip(lon[n]);
                    place.filter(|(lat, lon)| is_on_earth(*lat, *lon))
                };
                let mine = place(me)?;
                // Most are ruled out by latitude alone, which saves the slow sums.
                let degrees = (within / EARTH).to_degrees() + 1e-9;
                let near = |p: (f64, f64)| {
                    (p.0 - mine.0).abs() <= degrees && (p == mine || distance(p, mine) <= within)
                };
                Some(others(lat.len(), me, |n| place(n).is_some_and(near)))
            }
        }
    }
}

/// Whether two texts are the same, whatever their capitals.
fn is_same_text(a: &str, b: &str) -> bool {
    if a.is_ascii() && b.is_ascii() {
        return a.eq_ignore_ascii_case(b);
    }
    a == b || a.to_lowercase() == b.to_lowercase()
}

/// Kilometers between two places, each a latitude and longitude in degrees.
pub fn distance(a: (f64, f64), b: (f64, f64)) -> f64 {
    // The haversine formula, which stays exact for short distances.
    let [lat_a, lon_a, lat_b, lon_b] = [a.0, a.1, b.0, b.1].map(f64::to_radians);
    let half = |angle: f64| (angle / 2.0).sin().powi(2);
    let h = half(lat_b - lat_a) + lat_a.cos() * lat_b.cos() * half(lon_b - lon_a);
    2.0 * EARTH * h.clamp(0.0, 1.0).sqrt().asin()
}

/// Put together what several details found among `count` nodes: the nodes that
/// match on any of them, or only on all. The most alike come first.
pub fn combine(found: &[&[u32]], all: bool, count: usize) -> Vec<Alike> {
    let mut shared = vec![(0usize, 0.0f32, (f32::NEG_INFINITY, 0usize)); count];
    for (field, nodes) in found.iter().enumerate() {
        // The chance that a node matches at all, in bits. If half do, that's 1.
        let bits = (count as f32 / (nodes.len() + 1) as f32).log2().max(0.0);
        for &node in *nodes {
            let (matched, score, rarest) = &mut shared[node as usize];
            *matched += 1;
            *score += bits;
            if bits > rarest.0 {
                *rarest = (bits, field);
            }
        }
    }
    let needed = if all { found.len().max(1) } else { 1 };
    let mut alike: Vec<Alike> = shared
        .into_iter()
        .zip(0..)
        .filter(|((matched, ..), _)| *matched >= needed)
        .map(|((_, score, (_, field)), node)| Alike { node, score, field })
        .collect();
    alike.sort_unstable_by(|a, b| b.score.total_cmp(&a.score).then(a.node.cmp(&b.node)));
    alike
}

/// At most `most` of these, which have to be sorted as [`combine`] does. The most
/// alike come first; where only some of equally good ones fit, they're taken
/// evenly from all of them.
pub fn strongest(alike: &[Alike], most: usize) -> Vec<Alike> {
    if alike.len() <= most || most == 0 {
        return alike[..alike.len().min(most)].to_vec();
    }
    let last = alike[most - 1].score;
    let better = alike.partition_point(|a| a.score > last);
    let equal = alike.partition_point(|a| a.score >= last) - better;
    let room = most - better;
    let some = (0..room).map(|i| alike[better + i * equal / room]);
    alike[..better].iter().copied().chain(some).collect()
}

#[cfg(test)]
mod tests {
    use da_core::{Column, Graph, Kind};

    use super::*;

    fn network(columns: Vec<(&str, Values)>) -> Network {
        let n = columns[0].1.len();
        let columns = columns.into_iter().map(|(name, values)| Column {
            name: name.into(),
            values,
        });
        let names = (0..n).map(|i| i.to_string()).collect();
        let graph = Graph::new(n as u32, vec![]).unwrap();
        Network::new(graph, names, vec![], columns.collect()).unwrap()
    }

    fn scan(network: &Network) -> Vec<Field> {
        let summaries = network.summaries();
        fields(network, &summaries)
    }

    fn text(values: &[&str]) -> Values {
        Values::Text(values.iter().map(|v| v.to_string()).collect())
    }

    #[test]
    fn words_match_whatever_their_capitals() {
        let n = network(vec![("x", text(&["Köln", "KÖLN", " köln ", "", "Koln"]))]);
        let field = scan(&n)[0];
        assert_eq!(field.unit, Unit::Words);
        assert_eq!(field.matches(&n, 0), Some(vec![1, 2]));
        // Two unknowns have nothing in common.
        assert_eq!(field.matches(&n, 3), None);
        assert_eq!(field.matches(&n, 4), Some(vec![]));
    }

    #[test]
    fn numbers_and_times_match_when_near() {
        let numbers = Values::Number(
            [1.0, 1.5, 3.0]
                .map(Some)
                .into_iter()
                .chain([None])
                .collect(),
        );
        let times = Values::Time(vec![Some(0), Some(3_600), Some(3_601), None]);
        let n = network(vec![("n", numbers), ("t", times)]);
        let mut fields = scan(&n);
        fields[0].within = 0.5;
        assert_eq!(fields[0].matches(&n, 0), Some(vec![1]));
        fields[0].within = 0.0;
        assert_eq!(fields[0].matches(&n, 0), Some(vec![]));
        assert_eq!((fields[1].unit, fields[1].within), (Unit::Seconds, HOUR));
        assert_eq!(fields[1].matches(&n, 0), Some(vec![1]));
        assert_eq!(fields[1].matches(&n, 3), None);
    }

    #[test]
    fn coordinates_are_one_detail() {
        let lat = Values::Number(vec![Some(48.8566), Some(48.80), Some(51.5074), Some(500.0)]);
        let lon = Values::Number(vec![Some(2.3522), Some(2.13), Some(-0.1278), Some(0.0)]);
        let n = network(vec![("lat", lat), ("size", text(&["a"; 4])), ("lon", lon)]);
        // A typo in one of four is too many to be taken for coordinates.
        assert_eq!(scan(&n).len(), 3);
        let mut field = Field {
            source: Source::Place {
                latitude: 0,
                longitude: 2,
            },
            unit: Unit::Kilometers,
            within: NEARBY,
        };
        assert_eq!(field.matches(&n, 0), Some(vec![1]));
        field.within = 400.0;
        assert_eq!(field.matches(&n, 0), Some(vec![1, 2]));
        assert_eq!(field.matches(&n, 3), None);
    }

    #[test]
    fn distances_are_right() {
        let (paris, london) = ((48.8566, 2.3522), (51.5074, -0.1278));
        assert!((distance(paris, london) - 343.6).abs() < 1.0);
        // Across the date line, and halfway around.
        assert!((distance((0.0, 179.5), (0.0, -179.5)) - 111.2).abs() < 0.1);
        assert!((distance((90.0, 0.0), (-90.0, 0.0)) - 20_015.0).abs() < 1.0);
    }

    #[test]
    fn chooses_sensible_gaps() {
        let gap = |v: &[f64]| {
            let values = Values::Number(v.iter().copied().map(Some).collect());
            scan(&network(vec![("x", values)]))[0].within
        };
        let many: Vec<f64> = (0..1_000).map(f64::from).collect();
        assert_eq!(gap(&many), 5.0);
        assert_eq!(gap(&[1.0, 1.0, 1.0, 2.0, 2.0, 2.0]), 0.0);
        assert_eq!(gap(&[7.0]), 0.0);
        assert!(gap(&[-f64::MAX, -1.0, 1.0, f64::MAX]).is_finite());
    }

    #[test]
    fn rare_matches_count_for_more() {
        // Of 100 nodes, 1 to 60 share something common, and 5 and 70 something rare.
        let common: Vec<u32> = (1..=60).collect();
        let found: [&[u32]; 2] = [&common, &[5, 70]];
        let any = combine(&found, false, 100);
        assert_eq!(any.len(), 61);
        assert_eq!((any[0].node, any[0].field), (5, 1));
        assert_eq!((any[1].node, any[1].field), (70, 1));
        assert_eq!((any[2].node, any[2].field), (1, 0));
        let both = combine(&found, true, 100);
        assert_eq!(both.iter().map(|a| a.node).collect::<Vec<_>>(), [5]);
        assert!(combine(&[], true, 100).is_empty());
        // Matching everyone says nothing, but it's still a match.
        let everyone: Vec<u32> = (1..100).collect();
        let all = combine(&[&everyone], false, 100);
        assert_eq!((all.len(), all[0].score), (99, 0.0));
    }

    #[test]
    fn takes_evenly_from_equals() {
        let alike = |node, score| Alike {
            node,
            score,
            field: 0,
        };
        let mut all = vec![alike(500, 9.0)];
        all.extend((0..100).map(|n| alike(n, 1.0)));
        let some = strongest(&all, 5);
        let nodes: Vec<u32> = some.iter().map(|a| a.node).collect();
        assert_eq!(nodes, [500, 0, 25, 50, 75]);
        assert_eq!(strongest(&all, 1_000).len(), 101);
        assert!(strongest(&all, 0).is_empty());
    }

    #[test]
    fn unused_kinds_do_not_matter() {
        // Text that never repeats can still be compared.
        let n = network(vec![("id", text(&["a", "b", "c"]))]);
        assert_eq!(n.columns[0].values.summary().kind, Kind::Text);
        assert_eq!(scan(&n)[0].matches(&n, 0), Some(vec![]));
    }
}
