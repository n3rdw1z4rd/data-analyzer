//! What's different between two versions of a network.

use std::collections::HashMap;

use crate::{History, Network};

/// What happened to a node between two versions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fate {
    /// It's in neither.
    Absent,
    /// It's the same in both, apart from its links.
    Same,
    /// Only the later one has it.
    Appeared,
    /// Only the earlier one has it.
    Gone,
    /// It's in both, with other details.
    Updated,
}

/// The differences between an earlier and a later version.
#[derive(Clone, Debug)]
pub struct Comparison {
    /// The network as it was. Has every node there ever was, like all versions.
    pub earlier: Network,
    /// The network as it became.
    pub later: Network,
    /// What happened to each node.
    pub fates: Vec<Fate>,
    /// Links that only the later one has.
    pub links_added: Vec<[u32; 2]>,
    /// Links that only the earlier one has.
    pub links_gone: Vec<[u32; 2]>,
    /// How many links are in both with another strength.
    pub links_changed: u32,
}

/// One detail that's different.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Difference {
    /// The column it's in.
    pub column: usize,
    /// What it was, or nothing.
    pub before: String,
    /// What it became, or nothing.
    pub after: String,
}

impl Comparison {
    /// Compare two versions of a history.
    pub fn new(history: &History, earlier: usize, later: usize) -> Self {
        let (was, is) = (history.present(earlier), history.present(later));
        let (earlier, later) = (history.at(earlier), history.at(later));
        let fate = |n: usize| match (was[n], is[n]) {
            (false, false) => Fate::Absent,
            (false, true) => Fate::Appeared,
            (true, false) => Fate::Gone,
            (true, true) if differs(&earlier, &later, n as u32) => Fate::Updated,
            (true, true) => Fate::Same,
        };
        let fates = (0..was.len()).map(fate).collect();

        // There can be several links between the same two nodes. Those of the same
        // strength belong together, and the rest are paired up as far as they go.
        let (mut links_added, mut links_gone, mut links_changed) = (Vec::new(), Vec::new(), 0);
        let mut old = strengths(&earlier);
        for (ends, new) in strengths(&later) {
            let mut left = old.remove(&ends).unwrap_or_default();
            let mut unmatched = 0;
            for strength in new {
                match left.iter().position(|s| *s == strength) {
                    Some(same) => _ = left.swap_remove(same),
                    None => unmatched += 1,
                }
            }
            let changed = unmatched.min(left.len());
            links_changed += changed as u32;
            links_added.extend((changed..unmatched).map(|_| ends));
            links_gone.extend((changed..left.len()).map(|_| ends));
        }
        for (ends, left) in old {
            links_gone.extend(left.iter().map(|_| ends));
        }
        // Sorted, because a HashMap's own order changes from run to run.
        links_added.sort_unstable();
        links_gone.sort_unstable();
        Self {
            earlier,
            later,
            fates,
            links_added,
            links_gone,
            links_changed,
        }
    }

    /// The nodes with this fate, in the order of their names.
    pub fn with_fate(&self, fate: Fate) -> Vec<u32> {
        let nodes = (0..self.fates.len() as u32).filter(|&n| self.fates[n as usize] == fate);
        let mut nodes: Vec<u32> = nodes.collect();
        nodes.sort_by_key(|&n| &self.later.names[n as usize]);
        nodes
    }

    /// Which of a node's details are different.
    pub fn differences(&self, node: u32) -> Vec<Difference> {
        let columns = self.earlier.columns.iter().zip(&self.later.columns);
        let both = columns.enumerate().map(|(column, (a, b))| Difference {
            column,
            before: a.values.show(node),
            after: b.values.show(node),
        });
        both.filter(|d| d.before != d.after).collect()
    }
}

/// Whether any of a node's details is different.
fn differs(a: &Network, b: &Network, node: u32) -> bool {
    let mut columns = a.columns.iter().zip(&b.columns);
    columns.any(|(a, b)| !a.values.is_same(&b.values, node))
}

/// The strengths of the links between each two nodes.
fn strengths(network: &Network) -> HashMap<[u32; 2], Vec<f32>> {
    let mut all: HashMap<[u32; 2], Vec<f32>> = HashMap::new();
    let links = network.graph.links().iter();
    for (ends, &strength) in links.zip(&network.strength) {
        all.entry(*ends).or_default().push(strength);
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::history::{Recorder, Version};
    use crate::{Column, Graph, Values};

    fn version(names: &[&str], links: &[([u32; 2], f32)], kinds: &[&str]) -> Network {
        let (links, strength) = links.iter().copied().unzip();
        let words = |v: &[&str]| v.iter().map(|v| v.to_string()).collect::<Vec<_>>();
        let columns = vec![Column {
            name: "kind".into(),
            values: Values::Text(words(kinds).into()),
        }];
        let graph = Graph::new(names.len() as u32, links).unwrap();
        Network::new(graph, words(names), strength, columns).unwrap()
    }

    fn example() -> History {
        let mut recorder = Recorder::default();
        let first = version(
            &["a", "b", "c"],
            &[([0, 1], 1.0), ([0, 1], 2.0), ([1, 2], 1.0)],
            &["x", "y", "z"],
        );
        let last = version(
            &["a", "b", "d"],
            &[([0, 1], 2.0), ([1, 0], 1.0), ([0, 1], 3.0), ([0, 2], 1.0)],
            &["x", "yy", ""],
        );
        for (name, network) in [("1", first), ("2", last)] {
            let version = Version {
                name: name.into(),
                time: None,
            };
            recorder.add(version, &network);
        }
        recorder.finish()
    }

    #[test]
    fn tells_what_happened() {
        let c = Comparison::new(&example(), 0, 1);
        use Fate::*;
        // In the order they first came: a, b, c, d.
        assert_eq!(c.fates, [Same, Updated, Gone, Appeared]);
        assert_eq!(c.links_added, [[0, 3], [1, 0]]);
        assert_eq!(c.links_gone, [[1, 2]]);
        assert_eq!(c.links_changed, 1, "one of two between a and b");
        let changed = Difference {
            column: 0,
            before: "y".into(),
            after: "yy".into(),
        };
        assert_eq!(c.differences(1), [changed]);
        assert_eq!(c.with_fate(Appeared), [3]);
    }

    #[test]
    fn a_version_equals_itself() {
        let c = Comparison::new(&example(), 1, 1);
        assert!(
            c.fates
                .iter()
                .all(|f| matches!(f, Fate::Same | Fate::Absent))
        );
        assert!(c.links_added.is_empty() && c.links_gone.is_empty());
        assert_eq!(c.links_changed, 0);
    }
}
