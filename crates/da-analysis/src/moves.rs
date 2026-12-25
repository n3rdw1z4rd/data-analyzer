//! Which nodes went from one community to another between two versions.
//!
//! Communities have no identity of their own: the search numbers them anew each
//! time. So first find out which community of the later version continues which of
//! the earlier one, by the nodes they share. A node moved if it isn't in the one
//! that continues its old one.
//!
//! The search also places some nodes nearly at random. Those would seem to move
//! all the time, so a move only counts if both searches are certain.

use std::collections::HashMap;

use crate::communities::{Communities, NONE};

/// Nodes less certain than this, in either version, aren't judged.
pub const CERTAIN: f32 = 0.6;

/// A node in another community than before.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Move {
    /// Which node.
    pub node: u32,
    /// Its community in the earlier version.
    pub from: u32,
    /// Its community in the later version.
    pub to: u32,
}

/// How the communities of two versions compare.
#[derive(Clone, Debug, PartialEq)]
pub struct Moves {
    /// The nodes that moved, by community.
    pub moved: Vec<Move>,
    /// For each later community, the earlier one it continues, if any.
    pub continues: Vec<Option<u32>>,
    /// Nodes that may have moved, but it's uncertain.
    pub unsure: u32,
    /// Nodes that are in a community in both versions.
    pub shared: u32,
}

/// Compare the communities of two versions with the same node numbers.
pub fn moves(earlier: &Communities, later: &Communities) -> Moves {
    let both = || {
        let pairs = earlier.of.iter().zip(&later.of).zip(0u32..);
        pairs.filter(|((a, b), _)| **a != NONE && **b != NONE)
    };
    let mut overlap: HashMap<(u32, u32), u32> = HashMap::new();
    let mut was = vec![0u32; earlier.sizes.len()];
    let mut is = vec![0u32; later.sizes.len()];
    for ((&a, &b), _) in both() {
        *overlap.entry((a, b)).or_default() += 1;
        was[a as usize] += 1;
        is[b as usize] += 1;
    }
    // Largest overlap first. A community continues at most one other, so when one
    // splits, its largest part does.
    let mut pairs: Vec<((u32, u32), u32)> = overlap.into_iter().collect();
    pairs.sort_unstable_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    let mut continues = vec![None; later.sizes.len()];
    let mut continued = vec![false; earlier.sizes.len()];
    for ((a, b), shared) in pairs {
        let smaller = was[a as usize].min(is[b as usize]);
        let is_free = continues[b as usize].is_none() && !continued[a as usize];
        // A few nodes in common don't make it the same community.
        if is_free && shared * 2 >= smaller {
            continues[b as usize] = Some(a);
            continued[a as usize] = true;
        }
    }

    let (mut moved, mut unsure, mut shared) = (Vec::new(), 0, 0);
    for ((&from, &to), node) in both() {
        shared += 1;
        if continues[to as usize] == Some(from) {
            continue;
        }
        let n = node as usize;
        if earlier.certainty[n].min(later.certainty[n]) >= CERTAIN {
            moved.push(Move { node, from, to });
        } else {
            unsure += 1;
        }
    }
    moved.sort_by_key(|m| (m.from, m.to));
    Moves {
        moved,
        continues,
        unsure,
        shared,
    }
}

#[cfg(test)]
mod tests {
    use da_core::generate::Planted;
    use da_core::{Graph, Network, Pcg32};

    use super::*;
    use crate::communities::Search;

    fn communities(of: &[u32], certainty: f32) -> Communities {
        let count = of.iter().filter(|c| **c != NONE).max().map_or(0, |m| m + 1);
        let size = |c| of.iter().filter(|o| **o == c).count() as u32;
        Communities {
            of: of.to_vec(),
            certainty: vec![certainty; of.len()],
            sizes: (0..count).map(size).collect(),
            score: 0.5,
            shuffled: 0.1,
        }
    }

    #[test]
    fn numbers_do_not_matter() {
        let a = communities(&[0, 0, 0, 1, 1, NONE], 1.0);
        let b = communities(&[1, 1, 1, 0, 0, 0], 1.0);
        let m = moves(&a, &b);
        assert_eq!(m.continues, [Some(1), Some(0)]);
        assert_eq!((m.moved.len(), m.unsure, m.shared), (0, 0, 5));
    }

    #[test]
    fn finds_a_move_and_a_split() {
        let a = communities(&[0, 0, 0, 0, 0, 1, 1, 1], 1.0);
        // Node 0 joins the others, and nodes 3 and 4 split off.
        let b = communities(&[0, 1, 1, 2, 2, 0, 0, 0], 1.0);
        let m = moves(&a, &b);
        let nodes: Vec<u32> = m.moved.iter().map(|m| m.node).collect();
        assert_eq!(nodes, [0, 3, 4]);
        assert_eq!(m.continues[2], None, "a new one");
        let unsure = moves(&communities(&a.of, 0.3), &b);
        assert_eq!((unsure.moved.len(), unsure.unsure), (0, 3));
    }

    /// The same network twice, with the links of `share` percent of its nodes
    /// moved to another community, and `noise` percent of the others replaced.
    /// Returns how many reports were right, how many there were and how many
    /// nodes really moved.
    fn planted(nodes: u32, share: u32, noise: u32, seed: u64) -> (usize, usize, usize) {
        let made = Planted {
            nodes,
            links: nodes * 5,
            communities: 10,
            internal_percent: 85,
            seed,
        };
        let made = made.generate().unwrap();
        let mut rng = Pcg32::keyed(seed, 77, &[]);
        let mut home = made.community.clone();
        let mut truth = vec![false; nodes as usize];
        for n in 0..nodes as usize {
            if rng.below(100) < share {
                home[n] = (home[n] + 1 + rng.below(9)) % 10;
                truth[n] = true;
            }
        }
        let mut members = vec![Vec::new(); 10];
        (0..nodes).for_each(|n| members[home[n as usize] as usize].push(n));
        let links = made.graph.links().iter().map(|&[a, b]| {
            let is_moved = truth[a as usize] || truth[b as usize];
            let was_inside = made.community[a as usize] == made.community[b as usize];
            if (is_moved && was_inside) || rng.below(100) < noise {
                let group = &members[home[a as usize] as usize];
                [a, group[rng.below(group.len() as u32) as usize]]
            } else {
                [a, b]
            }
        });
        let network = |links: Vec<[u32; 2]>| {
            let strength = vec![1.0; links.len()];
            let names = (0..nodes).map(|n| n.to_string()).collect();
            Network::new(Graph::new(nodes, links).unwrap(), names, strength, vec![]).unwrap()
        };
        let after = network(links.collect());
        let before = network(made.graph.links().to_vec());
        let search = |n: &Network| Search::default().run(n, || true).unwrap();
        let found = moves(&search(&before), &search(&after));
        let right = found.moved.iter().filter(|m| truth[m.node as usize]);
        let real = truth.iter().filter(|t| **t).count();
        (right.count(), found.moved.len(), real)
    }

    #[test]
    fn finds_planted_moves() {
        for (share, noise) in [(5, 10), (10, 20)] {
            let (right, reports, real) = planted(1_000, share, noise, 1);
            assert!(right * 100 >= reports * 90, "{right} of {reports} right");
            assert!(right * 100 >= real * 95, "{right} of {real} found");
        }
        // Other links alone are no reason to report moves.
        let (_, reports, _) = planted(1_000, 0, 10, 1);
        assert!(reports <= 10, "{reports} reports");
    }
}
