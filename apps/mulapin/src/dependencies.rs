//! Dependency layers that were found, kept as three columns of the network.

use std::collections::BTreeMap;

use da_analysis::layers::{Dependencies, Layers, Toward};
use da_core::{Network, Values};

use crate::columns::put;
use crate::key_nodes::{known, top};

/// Most nodes in each list.
const MAX_TOP: usize = 50;
const TITLES: [&str; 3] = ["layer", "needs", "needed by"];

/// How many of the first `links` are between nodes to `keep`.
pub fn links_among(network: &Network, links: usize, keep: &[bool]) -> usize {
    let links = &network.graph.links()[..links];
    let is_inside = |ends: &&[u32; 2]| ends.iter().all(|&n| keep[n as usize]);
    links.iter().filter(is_inside).count()
}

/// The layers of a network, and how they were found.
#[derive(Clone, Debug, PartialEq)]
pub struct Layering {
    /// The columns with each node's layer, how many it needs, and how many need it.
    pub columns: [usize; 3],
    /// Links lead from what's needed to what needs it, instead of the other way.
    pub reversed: bool,
    /// They're about another version.
    pub outdated: bool,
    /// How many layers there are.
    pub count: u32,
    /// How many nodes are in them.
    pub nodes: usize,
    /// Groups of nodes that all need each other, largest first.
    pub cycles: Vec<Vec<u32>>,
    /// The nodes that need the most, highest first.
    pub neediest: Vec<u32>,
    /// The nodes that most others need, highest first.
    pub most_needed: Vec<u32>,
}

impl Layering {
    /// Add layers to a network, in place of any that `old` describes.
    pub fn add(
        network: &mut Network,
        old: Option<&Layering>,
        found: Layers,
        reversed: bool,
    ) -> Self {
        // A node without dependencies has no part in this.
        let known = |values: &[u32]| {
            let nodes = values.iter().zip(&found.layer);
            Values::Number(nodes.map(|(&v, l)| l.map(|_| v as f64)).collect())
        };
        let layers = found.layer.iter().map(|l| l.map(|l| l as f64));
        let values = [
            Values::Number(layers.collect()),
            known(&found.needs),
            known(&found.needed_by),
        ];
        let columns = put(network, old.map(|o| o.columns), TITLES, values);
        Self::describe(network, columns, reversed, found.cycles)
    }

    /// Sum up what the columns say.
    fn describe(
        network: &Network,
        columns: [usize; 3],
        reversed: bool,
        cycles: Vec<Vec<u32>>,
    ) -> Self {
        let layers: Vec<f64> = match &network.columns[columns[0]].values {
            Values::Number(values) => values.iter().flatten().copied().collect(),
            _ => Vec::new(),
        };
        let highest = layers.iter().copied().reduce(f64::max);
        Self {
            count: highest.map_or(0, |h| h as u32 + 1),
            nodes: layers.len(),
            neediest: top(network, columns[1], MAX_TOP),
            most_needed: top(network, columns[2], MAX_TOP),
            columns,
            reversed,
            outdated: false,
            cycles,
        }
    }

    /// Whether so much goes in one circle that the layers say little.
    pub fn is_mostly_circular(&self) -> bool {
        let largest = self.cycles.first().map_or(0, Vec::len);
        largest * 2 > self.nodes
    }

    /// A node's layer, and how many nodes it needs and need it. `None` for nodes
    /// without dependencies.
    pub fn about(&self, network: &Network, node: u32) -> Option<(u32, u32, u32)> {
        let value = |i: usize| match &network.columns[self.columns[i]].values {
            Values::Number(values) => values[node as usize].map(|v| v as u32),
            _ => None,
        };
        Some((value(0)?, value(1)?, value(2)?))
    }

    /// Write down how they were found, for project files.
    pub fn save(&self, network: &Network, mut put: impl FnMut(&str, String)) {
        for (i, &column) in self.columns.iter().enumerate() {
            put(&format!("layers {i}"), network.columns[column].name.clone());
        }
        put("layers reversed", self.reversed.to_string());
        put("layers outdated", self.outdated.to_string());
    }

    /// The reverse of [`Self::save`], given how many links are dependencies. `None`
    /// if there are none or it's senseless.
    pub fn restore(
        network: &Network,
        links: usize,
        view: &BTreeMap<String, String>,
    ) -> Option<Self> {
        let mut columns = [0; 3];
        for (i, column) in columns.iter_mut().enumerate() {
            let name = view.get(&format!("layers {i}"))?;
            *column = network.columns.iter().position(|c| c.name == *name)?;
            if !matches!(network.columns[*column].values, Values::Number(_)) {
                return None;
            }
        }
        let reversed = view.get("layers reversed").is_some_and(|v| v == "true");
        let outdated = view.get("layers outdated").is_some_and(|v| v == "true");
        // Quick to find again, so they aren't in the file. Nodes that took no part have
        // no layer.
        let part = known(network, columns[0]);
        let all = Dependencies {
            graph: &network.among(&part).graph,
            links: links_among(network, links, &part),
            reversed,
        };
        // Circles would be those of this version, though the rest isn't.
        let cycles = match outdated {
            true => Vec::new(),
            false => all.cycles(),
        };
        Some(Self {
            outdated,
            ..Self::describe(network, columns, reversed, cycles)
        })
    }
}

/// What to call following dependencies this way.
pub fn title(toward: Toward) -> &'static str {
    match toward {
        Toward::Needs => "What it needs",
        Toward::NeededBy => "What needs it",
    }
}

#[cfg(test)]
mod tests {
    use da_core::Graph;

    use super::*;

    /// An app needs a library, which goes in a circle with its tests and needs a
    /// base. The last link is from a rule. One node is apart.
    fn network() -> Network {
        let links = [[0, 1], [1, 2], [2, 1], [1, 3], [3, 0]];
        Network::new(
            Graph::new(5, links.to_vec()).unwrap(),
            ["app", "library", "tests", "base", "apart"]
                .map(String::from)
                .into(),
            vec![1.0; 5],
            vec![],
        )
        .unwrap()
    }

    fn found(network: &mut Network, reversed: bool) -> Layering {
        let all = Dependencies {
            graph: &network.graph,
            links: 4,
            reversed,
        };
        let layers = all.layers(|| true).unwrap();
        Layering::add(network, None, layers, reversed)
    }

    #[test]
    fn adds_columns_and_sums_them_up() {
        let mut n = network();
        let layering = found(&mut n, false);
        let names: Vec<&str> = n.columns.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, TITLES);
        assert_eq!((layering.count, layering.nodes), (3, 4));
        assert_eq!(layering.cycles, [[1, 2]]);
        assert_eq!((layering.neediest[0], layering.most_needed[0]), (0, 3));
        assert_eq!(layering.about(&n, 0), Some((2, 3, 0)));
        assert_eq!(layering.about(&n, 3), Some((0, 0, 3)));
        assert_eq!(layering.about(&n, 4), None);
        assert!(!layering.is_mostly_circular());
    }

    #[test]
    fn come_back_from_a_project_file() {
        for reversed in [false, true] {
            let mut n = network();
            let layering = found(&mut n, reversed);
            let mut view = BTreeMap::new();
            layering.save(&n, |name, value| {
                view.insert(name.to_string(), value);
            });
            assert_eq!(Layering::restore(&n, 4, &view), Some(layering));
            assert_eq!(Layering::restore(&n, 4, &BTreeMap::new()), None);
        }
    }
}
