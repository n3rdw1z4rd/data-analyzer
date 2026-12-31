//! A network as people know it: named nodes, links with a strength, and columns
//! of details about the nodes.

use std::collections::HashSet;
use std::ops::RangeInclusive;

use rayon::prelude::*;

use crate::generate::PlantedNetwork;
use crate::graph::Graph;
use crate::time;
use crate::words::Words;

/// Words with at most this many different values are a [`Kind::Category`].
const MAX_CATEGORIES: usize = 500;
/// Longitudes that make sense. Some count from -180 to 180, and others from 0 to 360.
pub const LONGITUDES: RangeInclusive<f64> = -180.0..=360.0;

/// A graph and what is known about it.
#[derive(Clone, Debug, PartialEq)]
pub struct Network {
    /// Which nodes are linked.
    pub graph: Graph,
    /// Each node's name, unique and stable: the same thing gets the same name
    /// every time it's imported.
    pub names: Vec<String>,
    /// Each link's strength, 0 or more. Only the order matters for drawing.
    pub strength: Vec<f32>,
    /// Details about the nodes.
    pub columns: Vec<Column>,
}

/// One detail about every node.
#[derive(Clone, Debug, PartialEq)]
pub struct Column {
    /// What the detail is called.
    pub name: String,
    /// One value per node.
    pub values: Values,
}

/// A column's values, all of one type.
#[derive(Clone, Debug, PartialEq)]
pub enum Values {
    /// Numbers. `None` is unknown.
    Number(Vec<Option<f64>>),
    /// Moments, in seconds since the start of 1970. `None` is unknown.
    Time(Vec<Option<i64>>),
    /// Words. Empty is unknown.
    Text(Words),
}

/// What a column is good for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Amounts, which can be compared and measured.
    Number,
    /// Dates and times.
    Time,
    /// A limited set of words that repeat, such as countries.
    Category,
    /// Words that are mostly different, such as names and descriptions.
    Text,
}

/// What a look at a whole column found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Summary {
    /// What it's good for.
    pub kind: Kind,
    /// How many values are known.
    pub known: usize,
    /// How many different ones there are.
    pub distinct: usize,
}

impl Values {
    /// How many values there are.
    pub fn len(&self) -> usize {
        match self {
            Self::Number(v) => v.len(),
            Self::Time(v) => v.len(),
            Self::Text(v) => v.len(),
        }
    }

    /// Whether there are none.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// One node's value, as shown to people. Empty if it's unknown.
    pub fn show(&self, node: u32) -> String {
        match self {
            Self::Number(v) => v[node as usize].map_or(String::new(), |n| n.to_string()),
            Self::Time(v) => v[node as usize].map_or(String::new(), time::format),
            Self::Text(v) => v[node as usize].to_string(),
        }
    }

    /// The first value that's known, as shown to people, to give an idea of the rest.
    pub fn example(&self) -> Option<String> {
        let known = match self {
            Self::Number(v) => v.iter().position(Option::is_some),
            Self::Time(v) => v.iter().position(Option::is_some),
            Self::Text(v) => v.iter().position(|text| !text.is_empty()),
        };
        known.map(|node| self.show(node as u32))
    }

    /// Whether a node has the same value in both.
    pub fn is_same(&self, other: &Self, node: u32) -> bool {
        let n = node as usize;
        match (self, other) {
            (Self::Number(a), Self::Number(b)) => a[n] == b[n],
            (Self::Time(a), Self::Time(b)) => a[n] == b[n],
            (Self::Text(a), Self::Text(b)) => a[n] == b[n],
            _ => false,
        }
    }

    /// Take some nodes' values from another column of the same type.
    pub fn copy_from(&mut self, other: &Self, nodes: &[u32]) {
        let each = nodes.iter().map(|&n| n as usize);
        match (self, other) {
            (Self::Number(to), Self::Number(from)) => each.for_each(|n| to[n] = from[n]),
            (Self::Time(to), Self::Time(from)) => each.for_each(|n| to[n] = from[n]),
            (Self::Text(to), Self::Text(from)) => to.copy_from(from, nodes),
            _ => {}
        }
    }

    /// Forget the values of all nodes except those to `keep`.
    pub fn keep(&mut self, keep: &[bool]) {
        // Rust: a function with a type parameter, since each kind has its own type of
        // value. `mem::take` leaves the type's empty value behind.
        fn blank<T: Default>(values: &mut [T], keep: &[bool]) {
            let gone = values.iter_mut().zip(keep).filter(|(_, keep)| !**keep);
            gone.for_each(|(value, _)| drop(std::mem::take(value)));
        }
        match self {
            Self::Number(values) => blank(values, keep),
            Self::Time(values) => blank(values, keep),
            Self::Text(values) => values.keep(keep),
        }
    }

    /// Look at every value. Takes a moment for a big column, so keep the answer.
    pub fn summary(&self) -> Summary {
        // Rust: `flatten` skips the `None`s. Numbers are compared by their bits,
        // since `f64` itself can't go in a set.
        let (known, distinct) = match self {
            Self::Number(v) => {
                let bits: HashSet<u64> = v.iter().flatten().map(|n| n.to_bits()).collect();
                (v.iter().flatten().count(), bits.len())
            }
            Self::Time(v) => {
                let times: HashSet<&i64> = v.iter().flatten().collect();
                (v.iter().flatten().count(), times.len())
            }
            Self::Text(v) => {
                let counts = v.different().iter().zip(v.counts());
                let used = counts.filter(|(word, rows)| !word.is_empty() && *rows > 0);
                used.fold((0, 0), |(known, words), (_, rows)| {
                    (known + rows, words + 1)
                })
            }
        };
        let kind = match self {
            Self::Number(_) => Kind::Number,
            Self::Time(_) => Kind::Time,
            // Each value has to appear about twice to be a group of anything.
            Self::Text(_) if distinct <= MAX_CATEGORIES && distinct * 2 <= known => Kind::Category,
            Self::Text(_) => Kind::Text,
        };
        Summary {
            kind,
            known,
            distinct,
        }
    }
}

impl Network {
    /// Put a network together, checking that every part has the right length.
    pub fn new(
        graph: Graph,
        names: Vec<String>,
        strength: Vec<f32>,
        columns: Vec<Column>,
    ) -> Result<Self, String> {
        let nodes = graph.node_count() as usize;
        if names.len() != nodes {
            return Err(format!("{nodes} nodes but {} names", names.len()));
        }
        if strength.len() != graph.links().len() {
            let links = graph.links().len();
            return Err(format!("{links} links but {} strengths", strength.len()));
        }
        if strength.iter().any(|s| !s.is_finite() || *s < 0.0) {
            return Err("a link's strength must be a number, 0 or more".into());
        }
        if let Some(c) = columns.iter().find(|c| c.values.len() != nodes) {
            let found = c.values.len();
            return Err(format!("{nodes} nodes but {found} values of {:?}", c.name));
        }
        Ok(Self {
            graph,
            names,
            strength,
            columns,
        })
    }

    /// The same nodes, with only the links between those to `keep`.
    pub fn among(&self, keep: &[bool]) -> Self {
        let links = self.graph.links().iter().zip(&self.strength);
        let inside = links.filter(|(ends, _)| ends.iter().all(|&n| keep[n as usize]));
        // Rust: `unzip` makes two lists of a list of pairs.
        let (links, strength): (Vec<[u32; 2]>, Vec<f32>) = inside.unzip();
        Self {
            graph: Graph::new(self.graph.node_count(), links).expect("the nodes exist"),
            names: self.names.clone(),
            strength,
            columns: self.columns.clone(),
        }
    }

    /// The columns that hold latitude and longitude, if there are any.
    pub fn coordinates(&self) -> Option<(usize, usize)> {
        // "start_lat" counts as well as "Latitude".
        let find = |wanted: &[&str], real: RangeInclusive<f64>| {
            self.columns.iter().position(|column| {
                let Values::Number(values) = &column.values else {
                    return false;
                };
                let name = column.name.to_lowercase();
                let mut words = name.split(|c: char| !c.is_alphanumeric());
                let known = || values.iter().flatten();
                let on_earth = known().filter(|v| real.contains(v)).count();
                // A few typos are fine, but not a column of something else.
                words.any(|word| wanted.contains(&word))
                    && on_earth > 0
                    && on_earth * 10 >= known().count() * 9
            })
        };
        let latitude = find(&["latitude", "lat"], -90.0..=90.0)?;
        let longitude = find(&["longitude", "long", "lon", "lng"], LONGITUDES)?;
        Some((latitude, longitude))
    }

    /// Look at every column. Takes a moment for a big network, so keep the answer.
    pub fn summaries(&self) -> Vec<Summary> {
        // Rust: each column on whichever core is free. The answers stay in order.
        let columns = self.columns.par_iter();
        columns.map(|c| c.values.summary()).collect()
    }

    /// How many links a node has, in and out.
    pub fn degree(&self, node: u32) -> usize {
        self.graph.outgoing(node).len() + self.graph.incoming(node).len()
    }
}

impl From<PlantedNetwork> for Network {
    /// Nodes are named by number, and their community becomes a column.
    fn from(planted: PlantedNetwork) -> Self {
        let community = planted
            .community
            .iter()
            .map(u32::to_string)
            .collect::<Words>();
        Self {
            names: (0..planted.graph.node_count())
                .map(|n| n.to_string())
                .collect(),
            graph: planted.graph,
            strength: planted.strength,
            columns: vec![Column {
                name: "community".into(),
                values: Values::Text(community),
            }],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn examples_are_the_first_known_value() {
        assert_eq!(
            Values::Number(vec![None, Some(1.5)]).example(),
            Some("1.5".into())
        );
        assert_eq!(Values::Time(vec![None]).example(), None);
        let words = Values::Text(vec!["", "a", "b"].into());
        assert_eq!(words.example(), Some("a".into()));
    }
    use crate::generate::Planted;

    #[test]
    fn checks_that_lengths_agree() {
        let graph = || Graph::new(2, vec![[0, 1]]).unwrap();
        let names = || vec!["a".to_string(), "b".to_string()];
        let column = |n| Column {
            name: "x".into(),
            values: Values::Number(vec![None; n]),
        };
        assert!(Network::new(graph(), names(), vec![1.0], vec![column(2)]).is_ok());
        assert!(Network::new(graph(), vec![], vec![1.0], vec![]).is_err());
        assert!(Network::new(graph(), names(), vec![], vec![]).is_err());
        assert!(Network::new(graph(), names(), vec![f32::NAN], vec![]).is_err());
        assert!(Network::new(graph(), names(), vec![-1.0], vec![]).is_err());
        assert!(Network::new(graph(), names(), vec![1.0], vec![column(3)]).is_err());
    }

    #[test]
    fn keeps_only_links_among_some_nodes() {
        let graph = Graph::new(4, vec![[0, 1], [1, 2], [3, 1], [2, 0]]).unwrap();
        let names = ["a", "b", "c", "d"].map(String::from).to_vec();
        let mut network = Network::new(graph, names, vec![1.0, 2.0, 3.0, 4.0], vec![]).unwrap();
        let some = network.among(&[true, true, true, false]);
        assert_eq!(some.graph.links(), [[0, 1], [1, 2], [2, 0]]);
        assert_eq!(some.strength, [1.0, 2.0, 4.0]);
        assert_eq!(some.names, network.names);

        network.columns.push(Column {
            name: "x".into(),
            values: Values::Number(vec![Some(1.0); 4]),
        });
        network.columns[0].values.keep(&[true, false, false, true]);
        let left = Values::Number(vec![Some(1.0), None, None, Some(1.0)]);
        assert_eq!(network.columns[0].values, left);
    }

    #[test]
    fn tells_categories_from_other_text() {
        let text = |values: &[&str]| Values::Text(values.iter().map(|v| v.to_string()).collect());
        let summary = text(&["a", "b", "a", "", "b"]).summary();
        assert_eq!((summary.known, summary.distinct), (4, 2));
        assert_eq!(summary.kind, Kind::Category);
        assert_eq!(text(&["a", "b", "c", "a"]).summary().kind, Kind::Text);
        assert_eq!(text(&["", ""]).summary().distinct, 0);
        let times = Values::Time(vec![Some(5), None, Some(5)]).summary();
        assert_eq!(
            (times.kind, times.known, times.distinct),
            (Kind::Time, 2, 1)
        );
    }

    #[test]
    fn finds_coordinates_by_name_and_range() {
        let network = |columns: &[(&str, f64)]| {
            let column = |&(name, value): &(&str, f64)| Column {
                name: name.into(),
                values: Values::Number(vec![Some(value), None]),
            };
            let names = vec!["a".into(), "b".into()];
            let columns = columns.iter().map(column).collect();
            Network::new(Graph::new(2, vec![]).unwrap(), names, vec![], columns).unwrap()
        };
        let found = |columns: &[(&str, f64)]| network(columns).coordinates();
        assert_eq!(
            found(&[("Longitude", 170.0), ("Latitude", 5.0)]),
            Some((1, 0))
        );
        // Oceans are often counted all the way around.
        assert_eq!(found(&[("lat", 5.0), ("lon", 275.0)]), Some((0, 1)));
        assert_eq!(found(&[("lat", 5.0), ("lon", 999.0)]), None);
        assert_eq!(
            found(&[("start_lat", 5.0), ("start_lng", 5.0)]),
            Some((0, 1))
        );
        assert_eq!(found(&[("lat", 5.0)]), None);
        assert_eq!(found(&[("lat", 5_000.0), ("lon", 5.0)]), None);
        assert_eq!(found(&[("flat", 5.0), ("lon", 5.0)]), None);
    }

    #[test]
    fn generated_networks_keep_their_communities() {
        let settings = Planted {
            nodes: 50,
            links: 100,
            communities: 3,
            ..Planted::default()
        };
        let planted = settings.generate().unwrap();
        let network = Network::from(planted.clone());
        assert_eq!(network.names[7], "7");
        let shown = network.columns[0].values.show(49);
        assert_eq!(shown, planted.community[49].to_string());
    }
}
