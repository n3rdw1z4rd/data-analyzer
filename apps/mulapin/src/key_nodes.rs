//! Key nodes that were found, kept as three columns of the network.

use std::cmp::Reverse;
use std::collections::BTreeMap;

use da_analysis::keys::{Bridge, Keys, Search, cuts};
use da_core::{Network, Values};

use crate::columns::put;

/// Most nodes in each list.
const MAX_TOP: usize = 50;

/// A way to be a key node. Each is a column.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Measure {
    /// How many shortest paths go through it.
    Paths,
    /// How much influential nodes link to it.
    Influence,
    /// How many nodes would be cut off without it.
    CutsOff,
}

impl Measure {
    pub const ALL: [Self; 3] = [Self::Paths, Self::Influence, Self::CutsOff];

    /// What its column is called.
    fn title(self) -> &'static str {
        match self {
            Self::Paths => "paths through %",
            Self::Influence => "influence %",
            Self::CutsOff => "cuts off",
        }
    }
}

/// The key nodes of a network, and how they were found.
#[derive(Clone, Debug, PartialEq)]
pub struct KeyNodes {
    /// The column for each of [`Measure::ALL`].
    pub columns: [usize; 3],
    /// How they were looked for.
    pub search: Search,
    /// How many nodes paths were followed from.
    pub starts: u32,
    /// Whether that was all of them.
    pub is_exact: bool,
    /// The links have changed since.
    pub outdated: bool,
    /// How many separate parts the network is in, without unlinked nodes.
    pub parts: u32,
    /// Connections that something hangs on, most first.
    pub bridges: Vec<Bridge>,
    /// The top nodes for each of [`Measure::ALL`], highest first.
    top: [Vec<u32>; 3],
}

impl KeyNodes {
    /// Add key nodes to a network, in place of any that `old` describes.
    pub fn add(network: &mut Network, old: Option<&KeyNodes>, found: Keys, search: Search) -> Self {
        // A node without links has no part in this.
        let numbers = |values: &mut dyn Iterator<Item = f64>| {
            let nodes = values.zip(0..);
            Values::Number(
                nodes
                    .map(|(v, n)| (network.degree(n) > 0).then(|| rounded(v)))
                    .collect(),
            )
        };
        let values = [
            numbers(&mut found.between.iter().map(|v| v * 100.0)),
            numbers(&mut found.influence.iter().map(|v| v * 100.0)),
            numbers(&mut found.cuts.cuts_off.iter().map(|&v| v as f64)),
        ];
        let titles = Measure::ALL.map(Measure::title);
        let columns = put(network, old.map(|o| o.columns), titles, values);
        Self {
            top: columns.map(|c| top(network, c, MAX_TOP)),
            columns,
            search,
            starts: found.starts,
            is_exact: found.is_exact,
            outdated: false,
            parts: found.cuts.parts,
            bridges: found.cuts.bridges,
        }
    }

    /// The column for a measure.
    pub fn column(&self, measure: Measure) -> usize {
        self.columns[measure as usize]
    }

    /// The top nodes for a measure, highest first.
    pub fn top(&self, measure: Measure) -> &[u32] {
        &self.top[measure as usize]
    }

    /// What's known about one node, in words. `None` for nodes without links.
    pub fn about(&self, network: &Network, node: u32) -> Option<String> {
        let value = |measure| match &network.columns[self.column(measure)].values {
            Values::Number(values) => values[node as usize],
            _ => None,
        };
        let paths = value(Measure::Paths)?;
        let about = if self.is_exact { "" } else { "about " };
        let mut text = format!("On {about}{paths}% of shortest paths.");
        let lost = value(Measure::CutsOff)?;
        if lost > 0.0 {
            let nodes = if lost == 1.0 { "node" } else { "nodes" };
            text += &format!(" Losing it would cut off {lost} {nodes}.");
        }
        Some(text)
    }

    /// Write down how they were found, for project files.
    pub fn save(&self, network: &Network, mut put: impl FnMut(&str, String)) {
        for (i, &column) in self.columns.iter().enumerate() {
            put(
                &format!("key nodes {i}"),
                network.columns[column].name.clone(),
            );
        }
        put("key nodes two way", self.search.two_way.to_string());
        put("key nodes budget", self.search.budget.to_string());
        put("key nodes seed", self.search.seed.to_string());
        put("key nodes starts", self.starts.to_string());
        put("key nodes exact", self.is_exact.to_string());
        put("key nodes outdated", self.outdated.to_string());
    }

    /// The reverse of [`Self::save`]. `None` if there are none or it's senseless.
    pub fn restore(network: &Network, view: &BTreeMap<String, String>) -> Option<Self> {
        let mut columns = [0; 3];
        for (i, column) in columns.iter_mut().enumerate() {
            let name = view.get(&format!("key nodes {i}"))?;
            *column = network.columns.iter().position(|c| c.name == *name)?;
            if !matches!(network.columns[*column].values, Values::Number(_)) {
                return None;
            }
        }
        let is = |name: &str| view.get(name).is_some_and(|v| v == "true");
        let outdated = is("key nodes outdated");
        // Quick to work out again, unless they'd be about other links. Nodes that took
        // no part have no number.
        let part = || network.among(&known(network, columns[0]));
        let cuts = (!outdated).then(|| cuts(&part().graph));
        Some(Self {
            top: columns.map(|c| top(network, c, MAX_TOP)),
            columns,
            search: Search {
                two_way: is("key nodes two way"),
                budget: view.get("key nodes budget")?.parse().ok()?,
                seed: view.get("key nodes seed")?.parse().ok()?,
            },
            starts: view.get("key nodes starts")?.parse().ok()?,
            is_exact: is("key nodes exact"),
            outdated,
            parts: cuts.as_ref().map_or(0, |c| c.parts),
            bridges: cuts.map_or(Vec::new(), |c| c.bridges),
        })
    }
}

/// Whether each node has a number in a column.
pub fn known(network: &Network, column: usize) -> Vec<bool> {
    match &network.columns[column].values {
        Values::Number(values) => values.iter().map(Option::is_some).collect(),
        _ => vec![false; network.names.len()],
    }
}

/// The nodes with the highest numbers in a column, if they're above 0.
pub fn top(network: &Network, column: usize, most: usize) -> Vec<u32> {
    let Values::Number(values) = &network.columns[column].values else {
        return Vec::new();
    };
    let known = values.iter().zip(0..).filter_map(|(v, n)| Some(((*v)?, n)));
    let mut nodes: Vec<(f64, u32)> = known.filter(|(v, _)| *v > 0.0).collect();
    // Of equals, the one with the most links first.
    nodes.sort_unstable_by(|a, b| {
        let by_links = |n| (Reverse(network.degree(n)), n);
        b.0.total_cmp(&a.0)
            .then_with(|| by_links(a.1).cmp(&by_links(b.1)))
    });
    nodes.truncate(most);
    nodes.into_iter().map(|(_, node)| node).collect()
}

/// Four digits that matter: 12.34567 becomes 12.35, and 0.00123456 0.001235.
fn rounded(value: f64) -> f64 {
    // Whole numbers are counts, and stay as they are.
    if value == value.round() {
        return value;
    }
    format!("{value:.3e}").parse().unwrap_or(value)
}

#[cfg(test)]
mod tests {
    use da_core::Graph;

    use super::*;

    /// Two triangles joined at node 2, a tail on 4, and a node apart.
    fn network() -> Network {
        let links = [[0, 1], [1, 2], [2, 0], [2, 3], [3, 4], [4, 2], [4, 5]];
        Network::new(
            Graph::new(7, links.to_vec()).unwrap(),
            (0..7).map(|n| format!("n{n}")).collect(),
            vec![1.0; 7],
            vec![],
        )
        .unwrap()
    }

    fn found(network: &mut Network) -> KeyNodes {
        let search = Search::default();
        let keys = search.run(network, || true).unwrap();
        KeyNodes::add(network, None, keys, search)
    }

    #[test]
    fn adds_columns_and_ranks_nodes() {
        let mut n = network();
        let keys = found(&mut n);
        let names: Vec<&str> = n.columns.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["paths through %", "influence %", "cuts off"]);
        assert_eq!(keys.top(Measure::CutsOff), [2, 4]);
        assert_eq!(keys.top(Measure::Paths)[0], 2);
        assert_eq!((keys.parts, keys.bridges.len()), (1, 1));
        assert_eq!(n.columns[2].values.show(2), "2");
        // No links, no part in it.
        assert_eq!(n.columns[0].values.show(6), "");
        assert_eq!(keys.about(&n, 6), None);
        let about = keys.about(&n, 4).unwrap();
        assert!(
            about.ends_with("Losing it would cut off 1 node."),
            "{about}"
        );
    }

    #[test]
    fn come_back_from_a_project_file() {
        let mut n = network();
        let mut keys = found(&mut n);
        let save = |keys: &KeyNodes| {
            let mut view = BTreeMap::new();
            keys.save(&n, |name, value| {
                view.insert(name.to_string(), value);
            });
            view
        };
        assert_eq!(KeyNodes::restore(&n, &save(&keys)), Some(keys.clone()));
        assert_eq!(KeyNodes::restore(&n, &BTreeMap::new()), None);
        // Bridges of other links aren't made up.
        keys.outdated = true;
        let restored = KeyNodes::restore(&n, &save(&keys)).unwrap();
        assert!(restored.outdated && restored.bridges.is_empty());
    }

    #[test]
    fn rounds_to_what_matters() {
        let shown = [12.34567, 0.00123456, 0.0, 1234.0, 99.99999].map(rounded);
        assert_eq!(shown, [12.35, 0.001235, 0.0, 1234.0, 100.0]);
    }
}
