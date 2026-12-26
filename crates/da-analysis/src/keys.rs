//! Finds key nodes: those that much of a network runs through, that important
//! nodes lead to, or that hold parts of it together.

use std::collections::VecDeque;

use da_core::hash::purpose;
use da_core::{Graph, Network, Pcg32};
use rayon::prelude::*;

const SAMPLE: u64 = purpose("path starts");

/// How likely influence is to move on along a link, instead of starting again
/// anywhere. This is the usual value.
const DAMPING: f64 = 0.85;
/// Influence is settled when it changes by less than this in total.
const SETTLED: f64 = 1e-10;
/// Paths are followed in this many batches. A fixed number, so the result
/// doesn't depend on how many cores there are.
const BATCHES: usize = 48;

/// How to look for key nodes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Search {
    /// Whether links have no direction that means anything.
    pub two_way: bool,
    /// About how many links to follow. If it takes more to go from every node to
    /// every other, paths start from only some, picked at random.
    pub budget: u64,
    /// The same seed picks the same nodes on every computer.
    pub seed: u64,
}

impl Default for Search {
    fn default() -> Self {
        Self {
            two_way: false,
            budget: 800_000_000,
            seed: 1,
        }
    }
}

/// Two linked nodes, where that link is all that joins two parts of the network.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bridge {
    /// The nodes it joins, lowest first.
    pub ends: [u32; 2],
    /// How many nodes are in the smaller part.
    pub cuts_off: u32,
}

/// What would come apart if one node or one connection were lost.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cuts {
    /// For each node, how many others would lose touch with the largest part that
    /// remains of what they were connected to.
    pub cuts_off: Vec<u32>,
    /// The connections that something hangs on, most first.
    pub bridges: Vec<Bridge>,
    /// How many separate parts with links there are now.
    pub parts: u32,
}

/// The key nodes of a network.
#[derive(Clone, Debug, PartialEq)]
pub struct Keys {
    /// For each node, the share of shortest paths between other nodes that go
    /// through it, from 0 to 1. This is called betweenness.
    pub between: Vec<f64>,
    /// How many nodes the paths were followed from.
    pub starts: u32,
    /// Whether that's all nodes with links, so that `between` is exact.
    pub is_exact: bool,
    /// Each node's share of influence: being linked to by influential nodes gives
    /// more. They add up to 1. This is called PageRank.
    pub influence: Vec<f64>,
    /// What would come apart.
    pub cuts: Cuts,
}

impl Search {
    /// How many separate pieces of work there are.
    pub fn steps(&self) -> u32 {
        BATCHES as u32 + 2
    }

    /// Find the key nodes. `step` is called after each piece of work, from any
    /// thread; return `false` to give up, and get `None`.
    ///
    /// Direction only matters for influence. For paths and for what would come
    /// apart, links are followed both ways, and several between the same two
    /// nodes count as one.
    pub fn run(&self, network: &Network, step: impl Fn() -> bool + Sync) -> Option<Keys> {
        let near = Near::new(&network.graph);
        let cuts = near.cuts();
        if !step() {
            return None;
        }
        let influence = influence(&network.graph, &network.strength, self.two_way);
        if !step() {
            return None;
        }

        let mut starts: Vec<u32> = (0..near.len() as u32)
            .filter(|&n| !near.of(n).is_empty())
            .collect();
        let linked = starts.len();
        let each = (linked + near.nodes.len()).max(1) as u64;
        // Even for a huge network, fewer than this would say little.
        let most = (self.budget / each).max(200) as usize;
        let is_exact = linked <= most;
        if !is_exact {
            // The first `most` cards of a shuffled deck.
            let mut rng = Pcg32::keyed(self.seed, SAMPLE, &[]);
            for i in 0..most {
                let j = i + rng.below((linked - i) as u32) as usize;
                starts.swap(i, j);
            }
            starts.truncate(most);
        }
        let batches: Option<Vec<Vec<f64>>> = (0..BATCHES)
            .into_par_iter()
            .map(|batch| {
                let mut paths = Paths::new(near.len());
                for &start in starts.iter().skip(batch).step_by(BATCHES) {
                    paths.follow(&near, start);
                }
                step().then_some(paths.through)
            })
            .collect();
        let mut between = vec![0.0; near.len()];
        for batch in batches? {
            between.iter_mut().zip(batch).for_each(|(sum, b)| *sum += b);
        }
        // Every pair of other nodes, seen from both ends.
        let scale = linked as f64 / starts.len().max(1) as f64 / pairs(near.len());
        between.iter_mut().for_each(|b| *b *= scale);
        Some(Keys {
            between,
            starts: starts.len() as u32,
            is_exact,
            influence,
            cuts,
        })
    }
}

impl Keys {
    /// Make shares go by some nodes only, for when only links between those counted. The
    /// numbers become what they'd be if there were no other nodes.
    pub fn share_among(&mut self, some: &[bool]) {
        let count = some.iter().filter(|s| **s).count();
        let scale = pairs(some.len()) / pairs(count);
        self.between.iter_mut().for_each(|b| *b *= scale);
        // The others got some influence, though nothing links to them. It would have
        // been spread over these in the same proportions.
        let inside = self.influence.iter_mut().zip(some);
        let mut sum = 0.0;
        for (influence, is_in) in inside {
            if *is_in {
                sum += *influence;
            } else {
                *influence = 0.0;
            }
        }
        if sum > 0.0 {
            self.influence.iter_mut().for_each(|i| *i /= sum);
        }
    }
}

/// How many paths there can be between the other nodes, for each of `count` nodes.
fn pairs(count: usize) -> f64 {
    let others = count as f64 - 1.0;
    (others * (others - 1.0)).max(1.0)
}

/// What would come apart if a node or a connection were lost.
pub fn cuts(graph: &Graph) -> Cuts {
    Near::new(graph).cuts()
}

/// Which nodes are next to each other. No directions, repeats or links from a
/// node to itself.
struct Near {
    /// Node `n`'s neighbours are at `offsets[n]..offsets[n + 1]`.
    offsets: Vec<usize>,
    nodes: Vec<u32>,
}

impl Near {
    fn new(graph: &Graph) -> Self {
        let links = graph.links();
        let mut offsets = vec![0];
        let mut nodes = Vec::with_capacity(links.len() * 2);
        for node in 0..graph.node_count() {
            let from = nodes.len();
            nodes.extend(graph.outgoing(node).iter().map(|&l| links[l as usize][1]));
            nodes.extend(graph.incoming(node).iter().map(|&l| links[l as usize][0]));
            nodes[from..].sort_unstable();
            // Keep the first of each, moved to the front.
            let mut kept = from;
            for i in from..nodes.len() {
                let is_repeat = kept > from && nodes[kept - 1] == nodes[i];
                if nodes[i] != node && !is_repeat {
                    nodes[kept] = nodes[i];
                    kept += 1;
                }
            }
            nodes.truncate(kept);
            offsets.push(kept);
        }
        Self { offsets, nodes }
    }

    fn len(&self) -> usize {
        self.offsets.len() - 1
    }

    fn of(&self, node: u32) -> &[u32] {
        &self.nodes[self.offsets[node as usize]..self.offsets[node as usize + 1]]
    }

    /// Walks each part once, as deep as it can before turning back (Tarjan's
    /// method). Where nothing further down has another way back up, that branch
    /// hangs on the node above it.
    fn cuts(&self) -> Cuts {
        const NEVER: u32 = u32::MAX;
        let count = self.len();
        // When each node was first reached, and the earliest node that can be
        // reached from its branch without going back the way it came.
        let mut reached = vec![NEVER; count];
        let mut earliest = vec![NEVER; count];
        // How many nodes are in its branch.
        let mut branch = vec![1u32; count];
        // The nodes in all branches that would come off with it, and the largest.
        let mut loose = vec![0u32; count];
        let mut largest = vec![0u32; count];
        let mut cuts_off = vec![0; count];
        let mut bridges = Vec::new();
        let (mut clock, mut parts) = (0, 0);
        // Each node on the way down, where it was reached from, and how many of
        // its neighbours were looked at. A list, because calling a function for
        // every step down could run out of stack.
        let mut way: Vec<(u32, u32, usize)> = Vec::new();
        let mut order: Vec<u32> = Vec::new();
        let mut joints: Vec<(u32, u32)> = Vec::new();
        for start in 0..count as u32 {
            if reached[start as usize] != NEVER || self.of(start).is_empty() {
                continue;
            }
            parts += 1;
            order.clear();
            joints.clear();
            way.push((start, NEVER, 0));
            reached[start as usize] = clock;
            earliest[start as usize] = clock;
            clock += 1;
            while let Some((node, from, next)) = way.last_mut() {
                let (node, from) = (*node, *from);
                let n = node as usize;
                if let Some(&other) = self.of(node).get(*next) {
                    *next += 1;
                    let o = other as usize;
                    if reached[o] == NEVER {
                        reached[o] = clock;
                        earliest[o] = clock;
                        clock += 1;
                        way.push((other, node, 0));
                    } else if other != from {
                        earliest[n] = earliest[n].min(reached[o]);
                    }
                    continue;
                }
                way.pop();
                order.push(node);
                if from == NEVER {
                    continue;
                }
                let f = from as usize;
                branch[f] += branch[n];
                earliest[f] = earliest[f].min(earliest[n]);
                if earliest[n] >= reached[f] {
                    loose[f] += branch[n];
                    largest[f] = largest[f].max(branch[n]);
                }
                if earliest[n] > reached[f] {
                    joints.push((node, from));
                }
            }
            let size = order.len() as u32;
            for &node in &order {
                let n = node as usize;
                let above = size - 1 - loose[n];
                cuts_off[n] = size - 1 - above.max(largest[n]);
            }
            bridges.extend(joints.iter().map(|&(node, from)| {
                let below = branch[node as usize];
                Bridge {
                    ends: [node.min(from), node.max(from)],
                    cuts_off: below.min(size - below),
                }
            }));
        }
        bridges.sort_unstable_by_key(|b| (std::cmp::Reverse(b.cuts_off), b.ends));
        Cuts {
            cuts_off,
            bridges,
            parts,
        }
    }
}

/// Follows shortest paths from one node after another (Brandes' method).
struct Paths {
    /// For each node, how much goes through it so far.
    through: Vec<f64>,
    /// How far away each node is, or -1 for unknown.
    distance: Vec<i32>,
    /// How many shortest paths lead there.
    ways: Vec<f64>,
    /// The share of paths to nodes farther on that go through it.
    share: Vec<f64>,
    /// Nodes in the order they were reached: nearest first.
    order: Vec<u32>,
    queue: VecDeque<u32>,
}

impl Paths {
    fn new(count: usize) -> Self {
        Self {
            through: vec![0.0; count],
            distance: vec![-1; count],
            ways: vec![0.0; count],
            share: vec![0.0; count],
            order: Vec::new(),
            queue: VecDeque::new(),
        }
    }

    fn follow(&mut self, near: &Near, start: u32) {
        self.distance[start as usize] = 0;
        self.ways[start as usize] = 1.0;
        self.queue.push_back(start);
        while let Some(node) = self.queue.pop_front() {
            self.order.push(node);
            let n = node as usize;
            for &other in near.of(node) {
                let o = other as usize;
                if self.distance[o] < 0 {
                    self.distance[o] = self.distance[n] + 1;
                    self.queue.push_back(other);
                }
                if self.distance[o] == self.distance[n] + 1 {
                    self.ways[o] += self.ways[n];
                }
            }
        }
        // Back from the farthest, handing each node's share to those before it.
        for &node in self.order.iter().rev() {
            let n = node as usize;
            let each = (1.0 + self.share[n]) / self.ways[n];
            for &other in near.of(node) {
                let o = other as usize;
                if self.distance[o] == self.distance[n] - 1 {
                    self.share[o] += self.ways[o] * each;
                }
            }
            if node != start {
                self.through[n] += self.share[n];
            }
        }
        // Clear only what was used, which is quicker for small parts.
        for node in self.order.drain(..) {
            let n = node as usize;
            (self.distance[n], self.ways[n], self.share[n]) = (-1, 0.0, 0.0);
        }
    }
}

/// Each node's share of influence. Stronger links pass on more.
fn influence(graph: &Graph, strength: &[f32], two_way: bool) -> Vec<f64> {
    let count = graph.node_count() as usize;
    let even = 1.0 / count.max(1) as f64;
    // If no link has any strength, they're all as good as each other.
    let is_flat = strength.iter().all(|s| *s <= 0.0);
    let weight = |link: usize| if is_flat { 1.0 } else { strength[link] as f64 };
    let mut leaving = vec![0.0; count];
    for (link, &[a, b]) in graph.links().iter().enumerate() {
        leaving[a as usize] += weight(link);
        if two_way {
            leaving[b as usize] += weight(link);
        }
    }
    let mut now = vec![even; count];
    // It settles long before this.
    for _ in 0..200 {
        // Nodes that lead nowhere share theirs among everyone.
        let stuck: f64 = now
            .iter()
            .zip(&leaving)
            .filter(|(_, l)| **l <= 0.0)
            .map(|(v, _)| v)
            .sum();
        let mut next = vec![(1.0 - DAMPING + DAMPING * stuck) * even; count];
        for (link, &[a, b]) in graph.links().iter().enumerate() {
            let (a, b, weight) = (a as usize, b as usize, weight(link));
            if weight <= 0.0 {
                continue;
            }
            next[b] += DAMPING * now[a] * weight / leaving[a];
            if two_way {
                next[a] += DAMPING * now[b] * weight / leaving[b];
            }
        }
        let change: f64 = now.iter().zip(&next).map(|(a, b)| (a - b).abs()).sum();
        now = next;
        if change < SETTLED {
            break;
        }
    }
    now
}

#[cfg(test)]
mod tests {
    use da_core::generate::Planted;

    use super::*;

    fn network(count: u32, links: &[(u32, u32, f32)]) -> Network {
        let ends = links.iter().map(|&(a, b, _)| [a, b]).collect();
        Network {
            names: (0..count).map(|n| n.to_string()).collect(),
            strength: links.iter().map(|l| l.2).collect(),
            graph: Graph::new(count, ends).unwrap(),
            columns: Vec::new(),
        }
    }

    /// Two squares joined by a chain, with a tail, a pair apart and a node alone.
    /// Some links repeat, and one leads to itself.
    fn squares() -> Network {
        #[rustfmt::skip]
        let links = [
            (0, 1, 2.0), (1, 2, 1.0), (2, 3, 1.0), (3, 0, 3.0), (3, 4, 1.0),
            (4, 5, 2.0), (5, 6, 1.0), (6, 7, 1.0), (7, 8, 4.0), (8, 5, 1.0),
            (8, 9, 1.0), (1, 0, 1.0), (10, 11, 2.0), (4, 4, 5.0), (4, 3, 1.0),
        ];
        network(13, &links)
    }

    fn find(network: &Network, search: Search) -> Keys {
        search.run(network, || true).unwrap()
    }

    fn assert_near(found: &[f64], expected: &[f64]) {
        assert_eq!(found.len(), expected.len());
        for (node, (f, e)) in found.iter().zip(expected).enumerate() {
            assert!((f - e).abs() < 1e-9, "node {node}: {f}, not {e}");
        }
    }

    // The expected numbers in these three come from NetworkX 3.7.
    #[test]
    fn shares_can_go_by_some_nodes_only() {
        let links = vec![[0, 1], [1, 2], [2, 0], [2, 3], [3, 4]];
        let strength = vec![1.0, 2.0, 1.0, 1.0, 3.0];
        let network = |count: u32| Network {
            graph: Graph::new(count, links.clone()).unwrap(),
            names: (0..count).map(|n| n.to_string()).collect(),
            strength: strength.clone(),
            columns: Vec::new(),
        };
        let alone = Search::default().run(&network(5), || true).unwrap();
        // Seven more nodes that have nothing to do with it.
        let mut among = Search::default().run(&network(12), || true).unwrap();
        among.share_among(&std::array::from_fn::<bool, 12, _>(|n| n < 5));
        for n in 0..5 {
            assert!((alone.between[n] - among.between[n]).abs() < 1e-9);
            assert!((alone.influence[n] - among.influence[n]).abs() < 1e-7);
        }
    }

    #[test]
    #[rustfmt::skip]
    fn paths_match_networkx() {
        let found = find(&squares(), Search::default());
        assert!(found.is_exact);
        assert_eq!(found.starts, 12);
        assert_near(&found.between, &[
            0.05303030303, 0.007575757576, 0.05303030303, 0.280303030303,
            0.30303030303, 0.318181818182, 0.045454545455, 0.015151515152,
            0.166666666667, 0.0, 0.0, 0.0, 0.0,
        ]);
    }

    #[test]
    #[rustfmt::skip]
    fn influence_matches_networkx() {
        let mut found = find(&squares(), Search::default());
        assert_near(&found.influence, &[
            0.1341657156, 0.1330433116, 0.0755458607, 0.0919527134, 0.0822237972,
            0.0774707336, 0.0848525769, 0.0911271437, 0.0964605255, 0.0599981767,
            0.0190024533, 0.0351545387, 0.0190024533,
        ]);
        found = find(&squares(), Search { two_way: true, ..Search::default() });
        assert_near(&found.influence, &[
            0.0954600192, 0.0699376323, 0.0400504591, 0.090656705, 0.1706276576,
            0.068236585, 0.0434448863, 0.0976407821, 0.1179371054, 0.0290534356,
            0.0823045267, 0.0823045267, 0.012345679,
        ]);
    }

    #[test]
    fn cuts_match_networkx() {
        let found = cuts(&squares().graph);
        assert_eq!(found.cuts_off, [0, 0, 0, 3, 4, 4, 0, 0, 1, 0, 0, 0, 0]);
        let bridge = |a, b, cuts_off| Bridge {
            ends: [a, b],
            cuts_off,
        };
        // The parts are: 0 to 4, 5 to 9, and 10 with 11.
        let bridges = [
            bridge(4, 5, 5),
            bridge(3, 4, 4),
            bridge(8, 9, 1),
            bridge(10, 11, 1),
        ];
        assert_eq!(found.bridges, bridges);
        assert_eq!(found.parts, 2);
    }

    /// Takes each node and connection away in turn, and counts what's left.
    #[test]
    fn cuts_are_what_really_comes_apart() {
        for seed in 1..=6 {
            // Few links, so there's plenty to cut.
            let planted = Planted {
                nodes: 150,
                links: 170,
                communities: 5,
                seed,
                ..Planted::default()
            };
            let graph = planted.generate().unwrap().graph;
            let near = Near::new(&graph);
            let found = near.cuts();
            // The size of the part around each node, without a node or connection.
            let size = |start: u32, gone: Option<u32>, cut: [u32; 2]| {
                let mut seen = [false; 150];
                seen[start as usize] = true;
                let mut open = vec![start];
                let mut size = 0;
                while let Some(node) = open.pop() {
                    size += 1;
                    for &other in near.of(node) {
                        let is_cut = cut == [node.min(other), node.max(other)];
                        if !is_cut && gone != Some(other) && !seen[other as usize] {
                            seen[other as usize] = true;
                            open.push(other);
                        }
                    }
                }
                size
            };
            let whole = [u32::MAX; 2];
            for node in 0..150 {
                let before = size(node, None, whole) - 1;
                let around = near.of(node).iter();
                let largest = around.map(|&o| size(o, Some(node), whole)).max();
                let lost = before - largest.unwrap_or(0);
                assert_eq!(found.cuts_off[node as usize], lost, "node {node}");
            }
            let mut bridges = Vec::new();
            for a in 0..150 {
                for &b in near.of(a).iter().filter(|b| **b > a) {
                    let (one, both) = (size(a, None, [a, b]), size(a, None, whole));
                    if one < both {
                        let cuts_off = one.min(both - one);
                        bridges.push(Bridge {
                            ends: [a, b],
                            cuts_off,
                        });
                    }
                }
            }
            bridges.sort_by_key(|b| (std::cmp::Reverse(b.cuts_off), b.ends));
            assert!(!bridges.is_empty());
            assert_eq!(found.bridges, bridges);
        }
    }

    #[test]
    fn a_sample_finds_the_same_nodes() {
        let made = Planted {
            nodes: 3_000,
            links: 12_000,
            communities: 10,
            ..Planted::default()
        };
        let made = made.generate().unwrap();
        let mut n = network(3_000, &[]);
        (n.graph, n.strength) = (made.graph, made.strength);
        let exact = find(&n, Search::default());
        let sampled = Search {
            budget: 10_000_000,
            ..Search::default()
        };
        let sampled = find(&n, sampled);
        assert!(exact.is_exact && !sampled.is_exact);
        assert!(sampled.starts < 500, "{}", sampled.starts);
        let top = |keys: &Keys| {
            let mut nodes: Vec<u32> = (0..3_000).collect();
            nodes.sort_by(|&a, &b| keys.between[b as usize].total_cmp(&keys.between[a as usize]));
            nodes.truncate(20);
            nodes
        };
        let (exact_top, sampled_top) = (top(&exact), top(&sampled));
        let same = exact_top.iter().filter(|n| sampled_top.contains(n)).count();
        assert!(same >= 16, "{same} of 20");
        let first = exact_top[0] as usize;
        assert!((sampled.between[first] / exact.between[first] - 1.0).abs() < 0.2);
    }

    #[test]
    fn copes_with_odd_networks() {
        let none = find(&network(0, &[]), Search::default());
        assert!(none.between.is_empty() && none.influence.is_empty());
        let one = find(&network(1, &[(0, 0, 1.0)]), Search::default());
        assert_eq!((one.between, one.cuts.cuts_off), (vec![0.0], vec![0]));
        assert_eq!(one.cuts.parts, 0);
        // Links without strength still count.
        let flat = find(&network(3, &[(0, 1, 0.0), (2, 1, 0.0)]), Search::default());
        assert_eq!(flat.between, [0.0, 1.0, 0.0]);
        assert!(flat.influence[1] > flat.influence[0]);
        assert!((flat.influence.iter().sum::<f64>() - 1.0).abs() < 1e-9);
    }

    #[test]
    fn a_long_chain_is_no_problem() {
        let links: Vec<[u32; 2]> = (1..200_000).map(|n| [n - 1, n]).collect();
        let found = cuts(&Graph::new(200_000, links).unwrap());
        assert_eq!(found.cuts_off[100_000], 99_999);
        assert_eq!(found.bridges.len(), 199_999);
        assert_eq!(found.bridges[0].cuts_off, 100_000);
    }

    #[test]
    fn gives_the_same_answer_every_time() {
        let n = squares();
        let first = find(&n, Search::default());
        let one_thread = rayon::ThreadPoolBuilder::new()
            .num_threads(1)
            .build()
            .unwrap();
        assert_eq!(one_thread.install(|| find(&n, Search::default())), first);
    }

    #[test]
    fn can_be_stopped() {
        let steps = std::sync::atomic::AtomicU32::new(0);
        let count = || steps.fetch_add(1, std::sync::atomic::Ordering::Relaxed) < u32::MAX;
        let search = Search::default();
        assert!(search.run(&squares(), count).is_some());
        assert_eq!(steps.into_inner(), search.steps());
        assert!(search.run(&squares(), || false).is_none());
    }
}
