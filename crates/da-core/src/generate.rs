//! Generated networks with planted communities. The answer is known, so they can
//! measure the analytics, and they come in any size, so they can test speed.

use std::collections::HashSet;

use crate::graph::Graph;
use crate::hash::purpose;
use crate::rng::Pcg32;

const SIZES: u64 = purpose("community sizes");
const PLACES: u64 = purpose("community places");
const NODES: u64 = purpose("node places");
const LINKS: u64 = purpose("links");

/// What to generate.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Planted {
    /// How many nodes.
    pub nodes: u32,
    /// How many links; at most [`Planted::max_links`].
    pub links: u32,
    /// How many communities, from 1 to `nodes`.
    pub communities: u32,
    /// Chance, in percent, that a link stays inside its source's community.
    pub internal_percent: u32,
    /// The same seed and settings give the same network everywhere.
    pub seed: u64,
}

impl Default for Planted {
    /// The render test's size.
    fn default() -> Self {
        Self {
            nodes: 100_000,
            links: 500_000,
            communities: 40,
            internal_percent: 85,
            seed: 42,
        }
    }
}

/// A generated network and its known answers.
#[derive(Clone, Debug)]
pub struct PlantedNetwork {
    /// The nodes and links themselves.
    pub graph: Graph,
    /// Each node's community. Community 0 is the largest.
    pub community: Vec<u32>,
    /// A place for each node, grouped by community. Four numbers, so 4D views
    /// need no other format; 3D views use the first three.
    pub positions: Vec<[f32; 4]>,
    /// Each link's strength in `(0, 1]`.
    pub strength: Vec<f32>,
}

impl Planted {
    /// Most links allowed for `nodes`: a quarter of all possible ones, so picking
    /// unused pairs at random always finishes.
    pub fn max_links(nodes: u32) -> u32 {
        let pairs = nodes as u64 * (nodes as u64).saturating_sub(1);
        (pairs / 4).min(u32::MAX as u64) as u32
    }

    /// Generate the network. The same settings always give the same network.
    pub fn generate(&self) -> Result<PlantedNetwork, String> {
        if self.communities == 0 || self.communities > self.nodes {
            return Err("there must be 1 community or more, and no more than nodes".into());
        }
        if self.internal_percent > 100 {
            return Err("the internal share is a percentage, 0 to 100".into());
        }
        let max = Self::max_links(self.nodes);
        if self.links > max {
            return Err(format!("{} nodes can have at most {max} links", self.nodes));
        }

        let starts = self.community_starts();
        let mut community = vec![0u32; self.nodes as usize];
        for (c, w) in starts.windows(2).enumerate() {
            community[w[0] as usize..w[1] as usize].fill(c as u32);
        }
        let positions = self.place(&starts, &community);
        let (links, strength) = self.link(&starts, &community);
        let graph = Graph::new(self.nodes, links).map_err(|e| e.to_string())?;
        Ok(PlantedNetwork {
            graph,
            community,
            positions,
            strength,
        })
    }

    /// Community `c` holds nodes `starts[c]..starts[c + 1]`. Sizes are uneven, as
    /// in real networks, and largest first.
    fn community_starts(&self) -> Vec<u32> {
        let n = self.communities as usize;
        let mut rng = Pcg32::keyed(self.seed, SIZES, &[]);
        let mut shares: Vec<u64> = (0..n).map(|_| 100 + rng.below(900) as u64).collect();
        shares.sort_unstable_by(|a, b| b.cmp(a));
        let total: u64 = shares.iter().sum();
        // Everyone gets one node, then the rest are shared out.
        let spare = (self.nodes - self.communities) as u64;
        let mut starts = vec![0u32];
        let mut sum = 0;
        for (i, share) in shares.iter().enumerate() {
            sum += share;
            starts.push((spare * sum / total) as u32 + i as u32 + 1);
        }
        starts
    }

    /// Scatter each community's nodes around a centre of its own.
    fn place(&self, starts: &[u32], community: &[u32]) -> Vec<[f32; 4]> {
        // Space for each node, so bigger networks spread out instead of packing.
        let space = 100.0 * (self.nodes as f32 / 100_000.0).cbrt_exact();
        let mut rng = Pcg32::keyed(self.seed, PLACES, &[]);
        let centres: Vec<([f32; 4], f32)> = starts
            .windows(2)
            .map(|w| {
                let share = (w[1] - w[0]) as f32 / self.nodes as f32;
                let mut at = in_ball(&mut rng).map(|v| v * space);
                if self.communities == 1 {
                    at = [0.0; 4];
                }
                (at, space * 0.6 * share.cbrt_exact())
            })
            .collect();
        let mut rng = Pcg32::keyed(self.seed, NODES, &[]);
        community
            .iter()
            .map(|&c| {
                let (at, spread) = centres[c as usize];
                at.map(|v| v + rng.bell() * spread)
            })
            .collect()
    }

    fn link(&self, starts: &[u32], community: &[u32]) -> (Vec<[u32; 2]>, Vec<f32>) {
        let mut rng = Pcg32::keyed(self.seed, LINKS, &[]);
        // Rust: this set is only asked "seen before?", never walked, so its
        // random order can't reach the result.
        let mut seen: HashSet<[u32; 2]> = HashSet::with_capacity(self.links as usize);
        let mut links = Vec::with_capacity(self.links as usize);
        let mut strength = Vec::with_capacity(self.links as usize);
        let mut misses = 0;
        while links.len() < self.links as usize {
            let from = rng.below(self.nodes);
            // A tiny community can run out of unused pairs; after a run of misses
            // take any pair, so this always finishes.
            let anywhere = misses > 50;
            let inside = !anywhere && rng.below(100) < self.internal_percent;
            let to = if inside {
                let c = community[from as usize] as usize;
                starts[c] + hub(&mut rng, starts[c + 1] - starts[c])
            } else if anywhere {
                rng.below(self.nodes)
            } else {
                // Across communities, links favour the hub at each one's start.
                let c = rng.below(self.communities) as usize;
                starts[c] + hub(&mut rng, starts[c + 1] - starts[c])
            };
            if from == to || !seen.insert([from, to]) {
                misses += 1;
                continue;
            }
            misses = 0;
            links.push([from, to]);
            // Links inside a community tend to be stronger.
            let u = 1.0 - rng.next_f32();
            strength.push(if inside { u } else { u * 0.5 });
        }
        (links, strength)
    }
}

/// An index in `0..n` that favours low ones, giving each community some hubs.
fn hub(rng: &mut Pcg32, n: u32) -> u32 {
    let u = rng.next_f32();
    ((u * u * n as f32) as u32).min(n - 1)
}

/// A random point in the 4D unit ball.
fn in_ball(rng: &mut Pcg32) -> [f32; 4] {
    loop {
        // Rust: `from_fn` calls the closure once per element, in order.
        let p: [f32; 4] = std::array::from_fn(|_| rng.next_f32() * 2.0 - 1.0);
        if p.iter().map(|v| v * v).sum::<f32>() <= 1.0 {
            return p;
        }
    }
}

trait CbrtExact {
    fn cbrt_exact(self) -> Self;
}

impl CbrtExact for f32 {
    /// Cube root from basic arithmetic only, so every platform agrees on the last
    /// bit (`f32::cbrt` may not). For values in about `0.00001..100000`.
    fn cbrt_exact(self) -> f32 {
        let mut x = if self > 1.0 { self } else { 1.0 };
        for _ in 0..60 {
            x = (2.0 * x + self / (x * x)) / 3.0;
        }
        x
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hash::{key, purpose};

    fn small() -> Planted {
        Planted {
            nodes: 2_000,
            links: 10_000,
            communities: 12,
            seed: 1,
            ..Planted::default()
        }
    }

    /// One number that changes if anything in the network does.
    fn digest(n: &PlantedNetwork) -> u64 {
        let links = n.graph.links().iter().flatten().map(|&v| v as u64);
        let places = n.positions.iter().flatten().map(|v| v.to_bits() as u64);
        let strength = n.strength.iter().map(|v| v.to_bits() as u64);
        let community = n.community.iter().map(|&c| c as u64);
        let all: Vec<u64> = links
            .chain(places)
            .chain(strength)
            .chain(community)
            .collect();
        key(0, purpose("digest"), &all)
    }

    #[test]
    fn same_seed_same_network_on_every_platform() {
        assert_eq!(digest(&small().generate().unwrap()), GOLDEN);
        let other = Planted { seed: 2, ..small() }.generate().unwrap();
        assert_ne!(digest(&other), GOLDEN);
    }
    const GOLDEN: u64 = 5_443_339_373_002_993_656;

    #[test]
    fn has_the_requested_shape() {
        let p = small();
        let n = p.generate().unwrap();
        assert_eq!(n.graph.node_count(), p.nodes);
        assert_eq!(n.graph.links().len(), p.links as usize);
        assert_eq!(n.strength.len(), p.links as usize);
        assert!(n.strength.iter().all(|&s| s > 0.0 && s <= 1.0));
        assert!(n.positions.iter().flatten().all(|v| v.is_finite()));
        let mut sizes = vec![0; p.communities as usize];
        for &c in &n.community {
            sizes[c as usize] += 1;
        }
        assert!(sizes.iter().all(|&s| s > 0));
        assert!(
            sizes.is_sorted_by(|a, b| a + 1 >= *b),
            "largest first: {sizes:?}"
        );
        let unique: HashSet<_> = n.graph.links().iter().collect();
        assert_eq!(unique.len(), p.links as usize, "no repeats");
        assert!(
            n.graph.links().iter().all(|l| l[0] != l[1]),
            "no self-links"
        );
    }

    #[test]
    fn communities_are_really_planted() {
        let n = small().generate().unwrap();
        let c = |v: u32| n.community[v as usize];
        let inside = n
            .graph
            .links()
            .iter()
            .filter(|l| c(l[0]) == c(l[1]))
            .count();
        let share = inside as f32 / n.graph.links().len() as f32;
        // 85% on purpose, plus the odd cross link that lands at home.
        assert!((0.83..0.90).contains(&share), "{share}");
    }

    #[test]
    fn extreme_settings_finish_or_explain() {
        let p = |nodes, links, communities| Planted {
            nodes,
            links,
            communities,
            ..small()
        };
        assert!(p(4, Planted::max_links(4), 4).generate().is_ok());
        assert!(p(1, 0, 1).generate().is_ok());
        assert!(p(300, Planted::max_links(300), 100).generate().is_ok());
        for bad in [p(0, 0, 1), p(10, 0, 0), p(10, 0, 11), p(4, 100, 1)] {
            assert!(bad.generate().is_err(), "{bad:?}");
        }
    }

    #[test]
    fn cube_roots_are_right() {
        for v in [0.00001f32, 0.02, 0.5, 1.0, 10.0, 100_000.0] {
            assert!((v.cbrt_exact() / v.cbrt() - 1.0).abs() < 1e-5, "{v}");
        }
    }
}
