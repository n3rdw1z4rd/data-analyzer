//! Links every pair of nodes with similar details.
//!
//! 80,000 nodes make over three billion pairs, too many to compare. So nodes are
//! first sorted into groups that could match at all: by equal words, by
//! neighbouring numbers, or by squares of a grid on the Earth.

use std::collections::{HashMap, HashSet};
use std::hash::Hash;

use da_core::{Graph, Network, Values};

use crate::alike::{EARTH, Field, Source, distance};
use crate::place::is_on_earth;

/// More links than this are refused: they'd be slow, and too many to mean much.
pub const MOST_LINKS: usize = 1_000_000;
/// Give up when more pairs than this would have to be compared.
const MOST_CHECKS: u64 = 300_000_000;
/// For nodes without a value.
const NOTHING: u32 = u32::MAX;

/// Why a rule was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TooMany {
    /// It would make this many links.
    Links(u64),
    /// It would make more than [`MOST_LINKS`]; counting stopped there.
    MoreLinks,
    /// It would take too long to find out.
    Checks,
}

/// A network with links made by a rule.
#[derive(Clone, Debug, PartialEq)]
pub struct Linked {
    /// The network. The links it kept come first.
    pub network: Network,
    /// How many links the rule made.
    pub made: usize,
    /// How many pairs match, but were linked already.
    pub skipped: usize,
    /// How many nodes got at least one of the new links.
    pub nodes: usize,
}

/// Link every two nodes that match on any of the `fields`, or on all of them.
/// Only the network's first `keep` links stay.
pub fn link_everyone(
    network: &Network,
    keep: usize,
    fields: &[Field],
    all: bool,
) -> Result<Linked, TooMany> {
    let pairs = find_pairs(network, fields, all)?;
    let kept = &network.graph.links()[..keep.min(network.graph.links().len())];
    let already: HashSet<[u32; 2]> = kept.iter().map(|&[a, b]| [a.min(b), a.max(b)]).collect();
    let found = pairs.len();
    let mut links = kept.to_vec();
    let mut strength = network.strength[..kept.len()].to_vec();
    let mut is_linked = vec![false; network.names.len()];
    for (pair, bits) in pairs {
        if !already.contains(&pair) {
            links.push(pair);
            strength.push(bits);
            pair.iter().for_each(|&n| is_linked[n as usize] = true);
        }
    }
    let made = links.len() - kept.len();
    let count = network.graph.node_count();
    Ok(Linked {
        network: Network {
            graph: Graph::new(count, links).expect("the nodes exist"),
            names: network.names.clone(),
            strength,
            columns: network.columns.clone(),
        },
        made,
        skipped: found - made,
        nodes: is_linked.iter().filter(|l| **l).count(),
    })
}

/// All pairs that match, lowest node first, in order. Each comes with how much
/// the match says, in bits: rare details count for more, as in
/// [`crate::alike::combine`].
fn find_pairs(
    network: &Network,
    fields: &[Field],
    all: bool,
) -> Result<Vec<([u32; 2], f32)>, TooMany> {
    let ready: Vec<Ready> = fields.iter().map(|f| Ready::new(network, f)).collect();
    let mut pairs = Vec::new();
    if all && !ready.is_empty() {
        let every: Vec<&Ready> = ready.iter().collect();
        search(&every, &[], &mut pairs)?;
    } else {
        for (i, field) in ready.iter().enumerate() {
            // Pairs that an earlier detail found are already in.
            search(&[field], &ready[..i], &mut pairs)?;
        }
    }
    pairs.sort_unstable();
    let bits: Vec<Vec<f32>> = ready.iter().map(Ready::bits).collect();
    let score = |[a, b]: [u32; 2]| {
        let matching = ready.iter().zip(&bits).filter(|(r, _)| r.is_match(a, b));
        // The two can have different numbers of neighbours, so take the middle.
        matching
            .map(|(_, bits)| (bits[a as usize] + bits[b as usize]) / 2.0)
            .sum()
    };
    Ok(pairs.into_iter().map(|pair| (pair, score(pair))).collect())
}

/// One detail, prepared for comparing many pairs.
enum Ready {
    /// Nodes match if they have the same number here. [`NOTHING`] never does.
    Same(Vec<u32>),
    /// Values match if they're at most this far apart.
    Near(Vec<Option<f64>>, f64),
    /// Places match if they're at most this many kilometres apart.
    Place(Vec<Option<Spot>>, f64),
}

/// A place on Earth.
#[derive(Clone, Copy)]
struct Spot {
    degrees: (f64, f64),
    /// The same place on a ball of radius 1, where nearness is easy to check.
    ball: [f64; 3],
}

impl Ready {
    fn new(network: &Network, field: &Field) -> Self {
        let values = |column: usize| &network.columns[column].values;
        match field.source {
            Source::Column(column) => match values(column) {
                Values::Text(v) => {
                    let words = v.different().iter().map(|t| t.trim().to_lowercase());
                    let number = number_off(words.map(|w| Some(w).filter(|w| !w.is_empty())));
                    Self::Same(v.places().iter().map(|&w| number[w as usize]).collect())
                }
                Values::Number(v) => Self::near(v.clone(), field.within),
                Values::Time(v) => {
                    let times = v.iter().map(|t| t.map(|t| t as f64));
                    Self::near(times.collect(), field.within)
                }
            },
            Source::Place {
                latitude,
                longitude,
            } => {
                let (Values::Number(lat), Values::Number(lon)) =
                    (values(latitude), values(longitude))
                else {
                    return Self::Same(vec![NOTHING; network.names.len()]);
                };
                let spot = |(lat, lon): (&Option<f64>, &Option<f64>)| {
                    let degrees = lat.zip(*lon).filter(|(a, b)| is_on_earth(*a, *b))?;
                    let (lat, lon) = (degrees.0.to_radians(), degrees.1.to_radians());
                    let ball = [lat.cos() * lon.cos(), lat.cos() * lon.sin(), lat.sin()];
                    Some(Spot { degrees, ball })
                };
                Self::Place(lat.iter().zip(lon).map(spot).collect(), field.within)
            }
        }
    }

    fn near(values: Vec<Option<f64>>, within: f64) -> Self {
        // Not a number, so not near anything either.
        let values = values.into_iter().map(|v| v.filter(|v| !v.is_nan()));
        if within > 0.0 {
            return Self::Near(values.collect(), within);
        }
        // Adding 0 turns -0 into 0, which has other bits but is equal.
        Self::Same(number_off(values.map(|v| v.map(|v| (v + 0.0).to_bits()))))
    }

    fn has_value(&self, node: usize) -> bool {
        match self {
            Self::Same(v) => v[node] != NOTHING,
            Self::Near(v, _) => v[node].is_some(),
            Self::Place(v, _) => v[node].is_some(),
        }
    }

    fn is_match(&self, a: u32, b: u32) -> bool {
        let (a, b) = (a as usize, b as usize);
        match self {
            Self::Same(v) => v[a] != NOTHING && v[a] == v[b],
            Self::Near(v, within) => v[a].zip(v[b]).is_some_and(|(a, b)| is_near(a, b, *within)),
            Self::Place(v, within) => v[a].zip(v[b]).is_some_and(|(a, b)| {
                // In a straight line through the ball, which is quick and rules
                // most out. A little slack leaves close calls to `distance`.
                let apart: f64 = (0..3).map(|i| (a.ball[i] - b.ball[i]).powi(2)).sum();
                apart.sqrt() <= reach(*within)
                    && (a.degrees == b.degrees || distance(a.degrees, b.degrees) <= *within)
            }),
        }
    }

    /// What a match here says about each node, in bits: the rarer, the more.
    fn bits(&self) -> Vec<f32> {
        let everyone = Groups::of(&[self], self.len());
        let mut similar = vec![1u32; self.len()];
        match self {
            Self::Same(v) => {
                let mut sizes: HashMap<u32, u32> = HashMap::new();
                v.iter().for_each(|&g| *sizes.entry(g).or_default() += 1);
                similar = v.iter().map(|g| sizes[g]).collect();
            }
            Self::Near(v, within) => {
                let sorted = sorted(v, &everyone);
                each_window(v, *within, &sorted, |i, end| {
                    similar[sorted[i].1 as usize] += (end - i - 1) as u32;
                    // Rust: adding one to a whole range would be slow, so those
                    // farther along are counted from the other side below.
                    true
                });
                let mut first = 0;
                for (i, &(_, node)) in sorted.iter().enumerate() {
                    let at = |i: usize| v[sorted[i].1 as usize].unwrap_or(f64::NAN);
                    while !is_near(at(first), at(i), *within) {
                        first += 1;
                    }
                    similar[node as usize] += (i - first) as u32;
                }
            }
            Self::Place(v, within) => {
                // Everyone in the squares around, which is about right.
                let grid = Grid::new(v, *within, &everyone);
                for (square, nodes) in &grid.squares {
                    let around = AROUND.iter().map(|step| grid.at(square, *step).len());
                    let back = AROUND.map(|step| step.map(|s| -s));
                    let behind = back.iter().map(|step| grid.at(square, *step).len());
                    let count = nodes.len() + around.sum::<usize>() + behind.sum::<usize>();
                    nodes
                        .iter()
                        .for_each(|&n| similar[n as usize] = count as u32);
                }
            }
        }
        let count = self.len() as f32;
        similar
            .iter()
            .map(|&n| (count / n as f32).log2().max(0.0))
            .collect()
    }

    fn len(&self) -> usize {
        match self {
            Self::Same(v) => v.len(),
            Self::Near(v, _) => v.len(),
            Self::Place(v, _) => v.len(),
        }
    }
}

fn is_near(a: f64, b: f64, within: f64) -> bool {
    a == b || (a - b).abs() <= within
}

/// How far apart places can be in a straight line through a ball of radius 1,
/// when they're this many kilometres apart on Earth, with a little slack.
fn reach(within: f64) -> f64 {
    let angle = (within / EARTH / 2.0).min(std::f64::consts::FRAC_PI_2);
    2.0 * angle.sin() * (1.0 + 1e-9) + 1e-9
}

/// Give equal values the same number, and [`NOTHING`] to nodes without one.
fn number_off<T: Hash + Eq>(values: impl Iterator<Item = Option<T>>) -> Vec<u32> {
    let mut numbers = HashMap::new();
    let number = |value: Option<T>| {
        let next = numbers.len() as u32;
        value.map_or(NOTHING, |v| *numbers.entry(v).or_insert(next))
    };
    values.map(number).collect()
}

/// Nodes sorted into groups that agree on everything that has to be the same.
struct Groups {
    /// Each node's group, or [`NOTHING`] if some detail is missing.
    of: Vec<u32>,
    /// How many nodes each group has.
    sizes: Vec<u64>,
}

impl Groups {
    fn of(fields: &[&Ready], count: usize) -> Self {
        let has_all = |n: usize| fields.iter().all(|f| f.has_value(n));
        let same: Vec<&Vec<u32>> = fields
            .iter()
            .filter_map(|f| match f {
                Ready::Same(v) => Some(v),
                _ => None,
            })
            .collect();
        let key = |n: usize| same.iter().map(|v| v[n]).collect::<Vec<u32>>();
        let of = number_off((0..count).map(|n| has_all(n).then(|| key(n))));
        let groups = of.iter().filter(|g| **g != NOTHING).max();
        let mut sizes = vec![0; groups.map_or(0, |g| *g as usize + 1)];
        for &group in of.iter().filter(|g| **g != NOTHING) {
            sizes[group as usize] += 1;
        }
        Self { of, sizes }
    }
}

/// Nodes with their group, sorted by group and then value.
fn sorted(values: &[Option<f64>], groups: &Groups) -> Vec<(u32, u32)> {
    let nodes = groups.of.iter().copied().zip(0u32..);
    let mut nodes: Vec<(u32, u32)> = nodes.filter(|(g, _)| *g != NOTHING).collect();
    let value = |n: u32| values[n as usize].unwrap_or(f64::NAN);
    nodes.sort_unstable_by(|a, b| {
        let by_value = value(a.1).total_cmp(&value(b.1));
        a.0.cmp(&b.0).then(by_value).then(a.1.cmp(&b.1))
    });
    nodes
}

/// Calls `see` for each place in `sorted`, with the end of the stretch after it
/// that's near enough. Stops when it returns `false`.
fn each_window(
    values: &[Option<f64>],
    within: f64,
    sorted: &[(u32, u32)],
    mut see: impl FnMut(usize, usize) -> bool,
) {
    let value = |i: usize| values[sorted[i].1 as usize].unwrap_or(f64::NAN);
    let mut end = 0;
    for i in 0..sorted.len() {
        end = end.max(i + 1);
        // Values only grow, so the end never has to go back.
        while end < sorted.len()
            && sorted[end].0 == sorted[i].0
            && is_near(value(i), value(end), within)
        {
            end += 1;
        }
        if !see(i, end) {
            return;
        }
    }
}

/// Half of the 26 squares around one, so each pair of squares comes up once.
const AROUND: [[i32; 3]; 13] = [
    [0, 0, 1],
    [0, 1, -1],
    [0, 1, 0],
    [0, 1, 1],
    [1, -1, -1],
    [1, -1, 0],
    [1, -1, 1],
    [1, 0, -1],
    [1, 0, 0],
    [1, 0, 1],
    [1, 1, -1],
    [1, 1, 0],
    [1, 1, 1],
];

/// Places sorted into little cubes, each as wide as places may be apart. So
/// everything near a place is in its own cube or one that touches it.
struct Grid {
    /// By group and position.
    squares: HashMap<(u32, [i32; 3]), Vec<u32>>,
}

impl Grid {
    fn new(spots: &[Option<Spot>], within: f64, groups: &Groups) -> Self {
        // Not too small, or the positions wouldn't fit in an `i32`.
        let size = reach(within).max(1e-6);
        let mut squares: HashMap<(u32, [i32; 3]), Vec<u32>> = HashMap::new();
        for (node, (spot, &group)) in spots.iter().zip(&groups.of).enumerate() {
            if let Some(spot) = spot.filter(|_| group != NOTHING) {
                let at = spot.ball.map(|v| (v / size).floor() as i32);
                squares.entry((group, at)).or_default().push(node as u32);
            }
        }
        Self { squares }
    }

    /// The nodes in the square a step away from another.
    fn at(&self, (group, at): &(u32, [i32; 3]), step: [i32; 3]) -> &[u32] {
        let there = std::array::from_fn(|i| at[i] + step[i]);
        self.squares
            .get(&(*group, there))
            .map_or(&[], Vec::as_slice)
    }

    /// How many pairs are in the same square or in neighbouring ones.
    fn count(&self) -> u64 {
        let pairs = |(square, nodes): (&(u32, [i32; 3]), &Vec<u32>)| {
            let n = nodes.len() as u64;
            let around: usize = AROUND.iter().map(|s| self.at(square, *s).len()).sum();
            n * (n - 1) / 2 + n * around as u64
        };
        self.squares.iter().map(pairs).sum()
    }
}

/// Add the pairs that match on all of `fields` and none of `except`.
fn search(fields: &[&Ready], except: &[Ready], pairs: &mut Vec<[u32; 2]>) -> Result<(), TooMany> {
    let count = fields[0].len();
    let groups = Groups::of(fields, count);

    // Any detail with a distance can lead the search. Take the one that leaves
    // the fewest pairs to compare.
    enum Lead {
        Window(usize, Vec<(u32, u32)>),
        Grid(Grid),
    }
    let mut lead: Option<(u64, Lead)> = None;
    for (i, field) in fields.iter().enumerate() {
        let (checks, how) = match field {
            Ready::Same(_) => continue,
            Ready::Near(values, within) => {
                let sorted = sorted(values, &groups);
                let mut checks = 0;
                each_window(values, *within, &sorted, |i, end| {
                    checks += (end - i - 1) as u64;
                    true
                });
                (checks, Lead::Window(i, sorted))
            }
            Ready::Place(spots, within) => {
                let grid = Grid::new(spots, *within, &groups);
                (grid.count(), Lead::Grid(grid))
            }
        };
        if lead.as_ref().is_none_or(|(fewest, _)| checks < *fewest) {
            lead = Some((checks, how));
        }
    }

    // Everything that's the same is settled by the groups. The rest isn't.
    let open: Vec<&&Ready> = fields
        .iter()
        .filter(|f| !matches!(f, Ready::Same(_)))
        .collect();
    let equal = || groups.sizes.iter().map(|n| n * (n - 1) / 2).sum();
    let checks = lead.as_ref().map_or_else(equal, |(checks, _)| *checks);
    // Then every pair looked at is a match, so this is how many there are.
    let is_exact = match &lead {
        None => true,
        Some((_, Lead::Window(..))) => open.len() == 1,
        Some((_, Lead::Grid(_))) => false,
    };
    if is_exact && checks > MOST_LINKS as u64 {
        return Err(TooMany::Links(checks));
    }
    if checks > MOST_CHECKS {
        return Err(TooMany::Checks);
    }

    // Returns whether there's room for more.
    let mut look = |a: u32, b: u32| {
        if open.iter().all(|f| f.is_match(a, b)) && !except.iter().any(|f| f.is_match(a, b)) {
            pairs.push([a.min(b), a.max(b)]);
        }
        pairs.len() <= MOST_LINKS
    };
    let mut has_room = true;
    match &lead {
        None => {
            let mut members: Vec<Vec<u32>> = vec![Vec::new(); groups.sizes.len()];
            let nodes = groups.of.iter().zip(0u32..);
            for (&group, node) in nodes.filter(|(g, _)| **g != NOTHING) {
                members[group as usize].push(node);
            }
            has_room = members.iter().all(|m| within_one(m, &mut look));
        }
        Some((_, Lead::Window(field, sorted))) => {
            if let Ready::Near(values, within) = fields[*field] {
                each_window(values, *within, sorted, |i, end| {
                    let after = &sorted[i + 1..end];
                    has_room = after.iter().all(|&(_, b)| look(sorted[i].1, b));
                    has_room
                });
            }
        }
        Some((_, Lead::Grid(grid))) => {
            has_room = grid.squares.iter().all(|(square, nodes)| {
                within_one(nodes, &mut look)
                    && AROUND.iter().all(|step| {
                        let others = grid.at(square, *step);
                        nodes.iter().all(|&a| others.iter().all(|&b| look(a, b)))
                    })
            });
        }
    }
    if has_room {
        Ok(())
    } else {
        Err(TooMany::MoreLinks)
    }
}

/// Look at every pair of these nodes, until `look` returns `false`.
fn within_one(nodes: &[u32], look: &mut impl FnMut(u32, u32) -> bool) -> bool {
    let mut rest = nodes.iter().enumerate();
    rest.all(|(i, &a)| nodes[i + 1..].iter().all(|&b| look(a, b)))
}

#[cfg(test)]
mod tests {
    use da_core::{Column, Pcg32};

    use super::*;
    use crate::alike::{Unit, combine};

    fn field(source: Source, unit: Unit, within: f64) -> Field {
        Field {
            source,
            unit,
            within,
        }
    }

    fn network(columns: Vec<Values>) -> Network {
        let n = columns[0].len();
        let columns = columns.into_iter().map(|values| Column {
            name: "x".into(),
            values,
        });
        Network::new(
            Graph::new(n as u32, vec![]).unwrap(),
            (0..n).map(|i| i.to_string()).collect(),
            vec![],
            columns.collect(),
        )
        .unwrap()
    }

    /// Nodes with a word, a number, a time and a place, some of them missing.
    fn mixed(n: usize) -> (Network, [Field; 4]) {
        let mut rng = Pcg32::keyed(7, 0, &[]);
        let mut pick = |most: u32| rng.next_u32() % most;
        let words = ["Rome", "rome ", "Köln", "KÖLN", "Oslo", ""];
        let text = (0..n)
            .map(|_| words[pick(6) as usize].to_string())
            .collect();
        let maybe = |v: f64, missing: bool| (!missing).then_some(v);
        let numbers = (0..n)
            .map(|_| maybe(pick(500) as f64 / 10.0 - 25.0, pick(9) == 0))
            .collect();
        let times = (0..n)
            .map(|_| (pick(9) != 0).then_some(pick(90_000) as i64))
            .collect();
        // Around the date line and the pole, where mistakes would show.
        let lat = (0..n)
            .map(|i| maybe(90.0 - pick(300) as f64 / 10.0, i % 11 == 0))
            .collect();
        let lon = (0..n).map(|_| Some((170.0 + pick(200) as f64 / 10.0 + 180.0) % 360.0 - 180.0));
        let network = network(vec![
            Values::Text(text),
            Values::Number(numbers),
            Values::Time(times),
            Values::Number(lat),
            Values::Number(lon.collect()),
        ]);
        let place = Source::Place {
            latitude: 3,
            longitude: 4,
        };
        let fields = [
            field(Source::Column(0), Unit::Words, 0.0),
            field(Source::Column(1), Unit::Number, 1.5),
            field(Source::Column(2), Unit::Seconds, 3_600.0),
            field(place, Unit::Kilometres, 200.0),
        ];
        (network, fields)
    }

    /// The slow way: ask every node who it matches.
    fn one_by_one(network: &Network, fields: &[Field], all: bool) -> Vec<[u32; 2]> {
        let n = network.names.len();
        let mut pairs = Vec::new();
        for node in 0..n as u32 {
            let found: Vec<Vec<u32>> = fields
                .iter()
                .map(|f| f.matches(network, node).unwrap_or_default())
                .collect();
            let found: Vec<&[u32]> = found.iter().map(Vec::as_slice).collect();
            let others = combine(&found, all, n).into_iter().map(|a| a.node);
            pairs.extend(others.filter(|&o| o > node).map(|o| [node, o]));
        }
        pairs.sort_unstable();
        pairs
    }

    #[test]
    fn agrees_with_asking_every_node() {
        let (network, fields) = mixed(400);
        // Every choice of details, as the bits of a number.
        for chosen in 1..16u32 {
            for scale in [0.0, 1.0, 20.0] {
                let mut some = Vec::new();
                for (i, f) in fields.iter().enumerate() {
                    if chosen >> i & 1 == 1 {
                        some.push(Field {
                            within: f.within * scale,
                            ..*f
                        });
                    }
                }
                for all in [false, true] {
                    let expected = one_by_one(&network, &some, all);
                    let found = find_pairs(&network, &some, all).unwrap();
                    assert!(
                        found
                            .iter()
                            .all(|(_, bits)| bits.is_finite() && *bits >= 0.0)
                    );
                    let found: Vec<_> = found.into_iter().map(|p| p.0).collect();
                    assert!(found == expected, "{chosen:04b} x{scale} all: {all}");
                    let is_worth_testing = scale == 0.0 || all || !expected.is_empty();
                    assert!(is_worth_testing);
                }
            }
        }
    }

    #[test]
    fn rare_matches_are_stronger() {
        let mut words = vec!["common"; 20];
        words.extend(["rare"; 2]);
        let n = network(vec![Values::Text(
            words.iter().map(|w| w.to_string()).collect(),
        )]);
        let rule = [field(Source::Column(0), Unit::Words, 0.0)];
        let linked = link_everyone(&n, 0, &rule, false).unwrap();
        assert_eq!((linked.made, linked.nodes), (20 * 19 / 2 + 1, 22));
        let links = linked.network.graph.links();
        let rare = links.iter().position(|l| *l == [20, 21]).unwrap();
        let strength = &linked.network.strength;
        assert!((strength[rare] - 11f32.log2()).abs() < 1e-5);
        assert!(strength[0] < 0.2);
        // Numbers count their neighbours on both sides.
        let near = Ready::Near([0.0, 1.0, 2.0, 9.0].map(Some).to_vec(), 1.0);
        let expected = [2.0, 3.0, 2.0, 1.0].map(|n: f32| (4.0 / n).log2());
        assert_eq!(near.bits(), expected);
    }

    #[test]
    fn keeps_other_links_and_does_not_double_them() {
        let mut n = network(vec![Values::Text(vec!["a"; 3].into())]);
        n.graph = Graph::new(3, vec![[2, 0], [0, 1]]).unwrap();
        n.strength = vec![5.0, 6.0];
        let rule = [field(Source::Column(0), Unit::Words, 0.0)];
        let linked = link_everyone(&n, 1, &rule, true).unwrap();
        assert_eq!(linked.network.graph.links(), [[2, 0], [0, 1], [1, 2]]);
        assert_eq!((linked.made, linked.skipped, linked.nodes), (2, 1, 3));
        assert_eq!(linked.network.strength[0], 5.0);
        // Applying it again on top of the same links changes nothing.
        let again = link_everyone(&linked.network, 1, &rule, true).unwrap();
        assert_eq!(again, linked);
        // Without a rule, only the links to keep are left.
        let none = link_everyone(&linked.network, 1, &[], true).unwrap();
        assert_eq!(none.network.graph.links(), [[2, 0]]);
    }

    #[test]
    fn refuses_huge_numbers_of_links_quickly() {
        let n = 100_000;
        let network = network(vec![
            Values::Text(vec!["same"; n].into()),
            Values::Number((0..n).map(|i| Some(i as f64)).collect()),
            Values::Number(vec![Some(10.0); n]),
            Values::Number(vec![Some(20.0); n]),
        ]);
        let place = Source::Place {
            latitude: 2,
            longitude: 3,
        };
        let word = field(Source::Column(0), Unit::Words, 0.0);
        let near = |within| field(Source::Column(1), Unit::Number, within);
        let place = field(place, Unit::Kilometres, 1.0);
        let refused = |f: &[Field], all| find_pairs(&network, f, all).unwrap_err();
        let everyone = n as u64 * (n as u64 - 1) / 2;
        assert_eq!(refused(&[word], true), TooMany::Links(everyone));
        assert_eq!(refused(&[near(1.0), word], false), TooMany::Links(everyone));
        assert_eq!(refused(&[place], true), TooMany::Checks);
        assert_eq!(refused(&[place, near(100.0)], true), TooMany::MoreLinks);
        // One narrow detail makes the others harmless.
        let found = find_pairs(&network, &[word, place, near(1.0)], true).unwrap();
        assert_eq!(found.len(), n - 1);
    }
}
