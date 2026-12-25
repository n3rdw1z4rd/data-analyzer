//! Finds what doesn't fit: links between groups that otherwise hardly touch, and
//! nodes that link out of their group far more than the others in it.
//!
//! Both are compared with chance. If the links that leave each group were handed
//! out at random, how many would go between these two? If a node were like the
//! rest of its group, how many of its links would leave? Only what is both very
//! unlikely and far from usual is reported.
//!
//! Among thousands of links, some look unlikely by luck. The Benjamini–Hochberg
//! method (1995) allows for that, by asking for more the more is tested.
//!
//! What's found is a lead to check, not a verdict: real networks have good reasons
//! for links that chance wouldn't give.

use da_core::Graph;

/// For nodes that aren't in a group.
pub const NONE: u32 = u32::MAX;
/// Links between two groups are only odd if there are at most this many for each
/// one that would be usual.
const FEW_LINKS: f64 = 0.25;
/// A node is only odd if the share of its links that stay in its group is at most
/// this much of what's usual there.
const FEW_INSIDE: f64 = 0.5;
/// Rounds of fitting what's usual between groups. It settles long before.
const ROUNDS: usize = 200;

/// How to look for what doesn't fit.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Search {
    /// The share of what's found that may be there by luck, going by chance alone.
    pub by_luck: f64,
}

impl Default for Search {
    fn default() -> Self {
        Self { by_luck: 0.05 }
    }
}

/// A connection between two groups that otherwise hardly touch.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OddLink {
    /// The two nodes, lowest first.
    pub ends: [u32; 2],
    /// How many connections there are between their groups, with this one.
    pub links: u32,
    /// How many there would be if chance decided.
    pub usual: f64,
    /// How unlikely so few are: 3 means one in 10³.
    pub surprise: f64,
    /// How many nodes both ends are linked to.
    pub shared: u32,
}

/// A node that links out of its group far more than others in it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OddNode {
    /// The node.
    pub node: u32,
    /// How many nodes in groups it's linked to.
    pub links: u32,
    /// How many of those are in other groups.
    pub outside: u32,
    /// The share of links that leave the group for the others in it, from 0 to 1.
    pub usual: f64,
    /// The other group it has the most links to, and how many.
    pub mostly: (u32, u32),
    /// How unlikely so many are: 3 means one in 10³.
    pub surprise: f64,
}

/// What doesn't fit in a network, most surprising first.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Odd {
    /// Connections between groups that otherwise hardly touch.
    pub links: Vec<OddLink>,
    /// Nodes that link out of their group far more than others in it.
    pub nodes: Vec<OddNode>,
}

impl Search {
    /// Compare with chance. `group` has each node's group, counting from 0, or
    /// [`NONE`]. Links count once per pair of nodes, whichever way they point:
    /// there and back isn't twice as telling.
    pub fn run(&self, graph: &Graph, group: &[u32]) -> Odd {
        let near = neighbours(graph);
        // Rust: `filter(..).max()` is `None` if no node is in a group.
        let last = group.iter().filter(|&&g| g != NONE).max();
        let Some(groups) = last.map(|&g| g as usize + 1) else {
            return Odd::default();
        };
        Odd {
            links: self.links(&near, group, groups),
            nodes: self.nodes(&near, group, groups),
        }
    }

    fn links(&self, near: &[Vec<u32>], group: &[u32], groups: usize) -> Vec<OddLink> {
        // Every connection between groups, sorted so that those between the same
        // two groups are together.
        let mut across = Vec::new();
        let mut leaving = vec![0u32; groups];
        for (a, near) in (0u32..).zip(near) {
            for &b in near.iter().filter(|&&b| b > a) {
                let (g, h) = (group[a as usize], group[b as usize]);
                if g != h && g != NONE && h != NONE {
                    across.push(([g.min(h), g.max(h)], [a, b]));
                    leaving[g as usize] += 1;
                    leaving[h as usize] += 1;
                }
            }
        }
        across.sort_unstable();
        let pull = fit(&leaving);
        // Rust: `chunk_by` gives slices whose neighbours are equal by the closure.
        let tests = across.chunk_by(|x, y| x.0 == y.0).map(|links| {
            let [g, h] = links[0].0;
            let usual = pull[g as usize] * pull[h as usize];
            (links, usual, ln_so_few(links.len() as u32, usual))
        });
        let tests: Vec<_> = tests.collect();
        let limit = self.limit(tests.iter().map(|t| t.2).collect());

        let mut odd = Vec::new();
        for (links, usual, ln_chance) in tests {
            if ln_chance > limit || links.len() as f64 > usual * FEW_LINKS {
                continue;
            }
            odd.extend(links.iter().map(|&(_, ends)| OddLink {
                ends,
                links: links.len() as u32,
                usual,
                surprise: surprise(ln_chance),
                shared: shared(near, ends),
            }));
        }
        // A sort that keeps the order of equals, so links of the same two groups
        // stay together.
        odd.sort_by(|a, b| b.surprise.total_cmp(&a.surprise));
        odd
    }

    fn nodes(&self, near: &[Vec<u32>], group: &[u32], groups: usize) -> Vec<OddNode> {
        // How many links each node has to other groups, and in all.
        let count = |node: usize| {
            let known = near[node].iter().map(|&n| group[n as usize]);
            let known = known.filter(|&g| g != NONE);
            known.fold((0u32, 0u32), |(outside, all), g| {
                (outside + u32::from(g != group[node]), all + 1)
            })
        };
        let counts: Vec<(u32, u32)> = (0..near.len()).map(count).collect();
        let mut totals = vec![(0u64, 0u64); groups];
        for (&g, &(outside, all)) in group.iter().zip(&counts).filter(|(g, _)| **g != NONE) {
            totals[g as usize].0 += outside as u64;
            totals[g as usize].1 += all as u64;
        }

        let nodes = (0..near.len()).filter(|&n| group[n] != NONE && counts[n].1 > 0);
        let tests = nodes.map(|n| {
            let (outside, all) = counts[n];
            let total = totals[group[n] as usize];
            // The others in the group, as this node may be what's odd. The extra 1
            // and 2 stand for not knowing: without them a small group in which no
            // other link leaves would make any that does impossible.
            let left = (total.0 - outside as u64) as f64 + 1.0;
            let usual = left / ((total.1 - all as u64) as f64 + 2.0);
            (n, usual, ln_so_many(outside, all, usual))
        });
        let tests: Vec<(usize, f64, f64)> = tests.collect();
        let limit = self.limit(tests.iter().map(|t| t.2).collect());

        let is_odd = |&(n, usual, ln_chance): &(usize, f64, f64)| {
            let (outside, all) = counts[n];
            let inside = (all - outside) as f64 / all as f64;
            ln_chance <= limit && inside <= (1.0 - usual) * FEW_INSIDE
        };
        let odd = tests.into_iter().filter(is_odd);
        let mut odd: Vec<OddNode> = odd
            .map(|(n, usual, ln_chance)| OddNode {
                node: n as u32,
                links: counts[n].1,
                outside: counts[n].0,
                usual,
                mostly: mostly(&near[n], group, group[n]),
                surprise: surprise(ln_chance),
            })
            .collect();
        odd.sort_by(|a, b| b.surprise.total_cmp(&a.surprise));
        odd
    }

    /// The Benjamini–Hochberg method: how unlikely something has to be, so that no
    /// more than `by_luck` of what passes is expected to be there by luck. Takes
    /// and gives natural logarithms, since chances can be too small for a number.
    fn limit(&self, mut ln_chances: Vec<f64>) -> f64 {
        ln_chances.sort_unstable_by(f64::total_cmp);
        let each = self.by_luck / ln_chances.len() as f64;
        let ranked = ln_chances.iter().zip(1u32..);
        let passing = ranked.filter(|&(&p, rank)| p <= (each * rank as f64).ln());
        passing.last().map_or(f64::NEG_INFINITY, |(&p, _)| p)
    }
}

/// Everyone each node is linked to, either way: sorted, once each, without itself.
fn neighbours(graph: &Graph) -> Vec<Vec<u32>> {
    let links = graph.links();
    let near = (0..graph.node_count()).map(|n| {
        let to = graph.outgoing(n).iter().map(|&l| links[l as usize][1]);
        let from = graph.incoming(n).iter().map(|&l| links[l as usize][0]);
        let mut near: Vec<u32> = to.chain(from).filter(|&o| o != n).collect();
        near.sort_unstable();
        near.dedup();
        near
    });
    near.collect()
}

/// How strongly each group attracts links from others, so that multiplying those
/// of two groups gives how many are usual between them. Added up over all other
/// groups, that's exactly how many links leave the group.
fn fit(leaving: &[u32]) -> Vec<f64> {
    let total: f64 = leaving.iter().map(|&l| l as f64).sum();
    let mut pull: Vec<f64> = leaving
        .iter()
        .map(|&l| l as f64 / total.max(1.0).sqrt())
        .collect();
    for _ in 0..ROUNDS {
        let sum: f64 = pull.iter().sum();
        for (pull, &leaving) in pull.iter_mut().zip(leaving) {
            let others = sum - *pull;
            if others > 0.0 {
                // Halfway there each time (on a scale of powers), or it would swing
                // back and forth.
                *pull = (*pull * leaving as f64 / others).sqrt();
            }
        }
    }
    pull
}

/// The other group with the most of these nodes, and how many.
fn mostly(near: &[u32], group: &[u32], own: u32) -> (u32, u32) {
    let mut others: Vec<u32> = near.iter().map(|&n| group[n as usize]).collect();
    others.retain(|&g| g != own && g != NONE);
    others.sort_unstable();
    let runs = others.chunk_by(|a, b| a == b);
    let most = runs.map(|run| (run[0], run.len() as u32));
    // Of equals, the first.
    most.rev().max_by_key(|m| m.1).unwrap_or((NONE, 0))
}

/// How many nodes both are linked to.
fn shared(near: &[Vec<u32>], [a, b]: [u32; 2]) -> u32 {
    let (a, b) = (&near[a as usize], &near[b as usize]);
    let (few, many) = if a.len() < b.len() { (a, b) } else { (b, a) };
    let is_shared = |n: &&u32| many.binary_search(n).is_ok();
    few.iter().filter(is_shared).count() as u32
}

/// From the logarithm of a chance to how many zeros it has.
fn surprise(ln_chance: f64) -> f64 {
    -ln_chance / std::f64::consts::LN_10
}

/// The logarithm of the chance of `count` or fewer when `usual` are expected, given
/// that there's at least one: only groups with a link between them are tested.
fn ln_so_few(count: u32, usual: f64) -> f64 {
    let k = count as f64;
    if k >= usual {
        return 0.0;
    }
    // The Poisson distribution. From `count` down to 1, each term is a fixed step
    // smaller than the one before, so there's no need for all of them.
    let (mut sum, mut term) = (1.0, 1.0);
    for i in (2..=count).rev() {
        term *= i as f64 / usual;
        sum += term;
        if term < sum * 1e-16 {
            break;
        }
    }
    let first = k * usual.ln() - usual - ln_factorial(count);
    let at_least_one = -(-usual).exp_m1();
    (first + f64::ln(sum) - at_least_one.ln()).min(0.0)
}

/// The logarithm of the chance that `count` or more out of `all` happen, if each
/// does with chance `each`.
fn ln_so_many(count: u32, all: u32, each: f64) -> f64 {
    let (k, n) = (count as f64, all as f64);
    if k <= n * each {
        return 0.0;
    }
    // The binomial distribution, from `count` up.
    let odds = each / (1.0 - each);
    let (mut sum, mut term) = (1.0, 1.0);
    for i in count..all {
        term *= (n - i as f64) / (i as f64 + 1.0) * odds;
        sum += term;
        if term < sum * 1e-16 {
            break;
        }
    }
    let ways = ln_factorial(all) - ln_factorial(count) - ln_factorial(all - count);
    let first = ways + k * each.ln() + (n - k) * (-each).ln_1p();
    (first + f64::ln(sum)).min(0.0)
}

/// The logarithm of 1 × 2 × … × `n`.
fn ln_factorial(n: u32) -> f64 {
    if n < 20 {
        return (2..=n).map(f64::from).product::<f64>().ln();
    }
    // Stirling's series, good to 13 digits from here on.
    let n = n as f64;
    let small = 1.0 / (12.0 * n) - 1.0 / (360.0 * n.powi(3)) + 1.0 / (1260.0 * n.powi(5));
    (n + 0.5) * n.ln() - n + 0.5 * (2.0 * std::f64::consts::PI).ln() + small
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use da_core::generate::Planted;
    use da_core::hash::purpose;
    use da_core::{Network, Pcg32};

    use super::*;
    use crate::communities;

    /// A network with known oddities. Groups are in a ring, and links leave them
    /// only for the two on either side. A few links ignore that, and a few nodes
    /// link to anyone.
    struct Ring {
        graph: Graph,
        group: Vec<u32>,
        odd_nodes: HashSet<u32>,
        odd_links: HashSet<[u32; 2]>,
    }

    const GROUPS: u32 = 20;

    fn far(a: u32, b: u32) -> bool {
        let apart = a.abs_diff(b);
        apart.min(GROUPS - apart) > 2
    }

    fn ring(size: u32, links_each: u32, seed: u64) -> Ring {
        let mut rng = Pcg32::keyed(seed, purpose("ring"), &[]);
        let nodes = GROUPS * size;
        let group: Vec<u32> = (0..nodes).map(|n| n / size).collect();
        let odd_nodes: HashSet<u32> = (0..10).map(|_| rng.below(nodes)).collect();
        let mut links = Vec::new();
        for a in 0..nodes {
            // Enough links to stand out: ones it gets from its own group look normal.
            let is_odd = odd_nodes.contains(&a);
            for _ in 0..links_each * if is_odd { 4 } else { 1 } {
                let own = group[a as usize];
                let b = if is_odd {
                    rng.below(nodes)
                } else if rng.below(100) < 80 {
                    own * size + rng.below(size)
                } else {
                    let step = [1, 2, GROUPS - 1, GROUPS - 2][rng.below(4) as usize];
                    (own + step) % GROUPS * size + rng.below(size)
                };
                links.push([a, b]);
            }
        }
        let mut placed = 0;
        while placed < 20 {
            let link = [rng.below(nodes), rng.below(nodes)];
            if far(group[link[0] as usize], group[link[1] as usize]) {
                links.push(link);
                placed += 1;
            }
        }
        let is_far = |l: &&[u32; 2]| far(group[l[0] as usize], group[l[1] as usize]);
        let odd_links = links.iter().filter(is_far);
        let odd_links = odd_links.map(|&[a, b]| [a.min(b), a.max(b)]).collect();
        Ring {
            graph: Graph::new(nodes, links).unwrap(),
            group,
            odd_nodes,
            odd_links,
        }
    }

    /// Of what was found, how many are right; of what there is, how many were found.
    #[derive(Default)]
    struct Score {
        right: usize,
        found: usize,
        there: usize,
    }

    impl Score {
        fn add<T: std::hash::Hash + Eq>(
            &mut self,
            found: impl Iterator<Item = T>,
            truth: &HashSet<T>,
        ) {
            for item in found {
                self.found += 1;
                self.right += usize::from(truth.contains(&item));
            }
            self.there += truth.len();
        }

        fn precision(&self) -> f64 {
            self.right as f64 / self.found.max(1) as f64
        }

        fn recall(&self) -> f64 {
            self.right as f64 / self.there as f64
        }
    }

    /// Scores for links and nodes over several networks, with the real groups or
    /// with those that the community search finds.
    fn measure(size: u32, links_each: u32, seeds: std::ops::Range<u64>, find: bool) -> [Score; 2] {
        let mut scores = [Score::default(), Score::default()];
        for seed in seeds {
            let ring = ring(size, links_each, seed);
            let mut group = ring.group.clone();
            if find {
                let count = ring.graph.links().len();
                let names = (0..group.len()).map(|n| n.to_string()).collect();
                let network = Network::new(ring.graph.clone(), names, vec![1.0; count], vec![]);
                let search = communities::Search {
                    starts: 3,
                    shuffles: 0,
                    ..Default::default()
                };
                group = search.run(&network.unwrap(), || true).unwrap().of;
            }
            let odd = Search::default().run(&ring.graph, &group);
            scores[0].add(odd.links.iter().map(|l| l.ends), &ring.odd_links);
            scores[1].add(odd.nodes.iter().map(|n| n.node), &ring.odd_nodes);
        }
        scores
    }

    /// The plan has a table of these. To print it again, run this test with
    /// `-- --nocapture`.
    #[test]
    fn finds_what_was_planted() {
        println!("nodes, links each, groups: precision and recall for links, nodes");
        for (size, links_each) in [(50, 3), (50, 10), (200, 5)] {
            for find in [false, true] {
                let [links, nodes] = measure(size, links_each, 0..10, find);
                println!(
                    "{}, {links_each}, {}: {:.2} {:.2}, {:.2} {:.2}",
                    size * GROUPS,
                    if find { "found" } else { "known" },
                    links.precision(),
                    links.recall(),
                    nodes.precision(),
                    nodes.recall(),
                );
                // What it says is right, even where it can't say much.
                assert!(links.found == 0 || links.precision() > 0.85);
                assert!(nodes.precision() > 0.95 && nodes.recall() > 0.9);
                if size == 200 {
                    assert!(links.recall() > if find { 0.6 } else { 0.9 });
                }
            }
        }
    }

    /// Where links leave groups for just anywhere, there's nothing to find.
    #[test]
    fn finds_hardly_anything_where_chance_decides() {
        let mut found = [0, 0];
        for seed in 0..40 {
            let planted = Planted {
                nodes: 2_000,
                links: 10_000,
                communities: 20,
                seed,
                ..Planted::default()
            };
            let made = planted.generate().unwrap();
            let odd = Search::default().run(&made.graph, &made.community);
            found[0] += usize::from(!odd.links.is_empty());
            found[1] += usize::from(!odd.nodes.is_empty());
        }
        // By luck, up to 1 in 20 networks may have some.
        assert!(found[0] <= 2 && found[1] <= 2, "{found:?}");
    }

    #[test]
    fn usual_adds_up_to_what_leaves() {
        let leaving = [120, 40, 0, 95, 7, 60];
        let pull = fit(&leaving);
        let sum: f64 = pull.iter().sum();
        for (p, l) in pull.iter().zip(leaving) {
            assert!((p * (sum - p) - l as f64).abs() < 1e-6, "{p} {l}");
        }
        assert_eq!(fit(&[]), Vec::<f64>::new());
        // Everything goes to the first: hard to fit, but no nonsense either.
        assert!(fit(&[10, 4, 6]).iter().all(|p| p.is_finite()));
    }

    #[test]
    fn chances_are_right() {
        // Worked out with SciPy.
        let close = |a: f64, b: f64| assert!((a - b).abs() < 1e-9 * b.abs().max(1.0), "{a} {b}");
        close(ln_so_few(1, 8.4), -6.271543401540);
        close(ln_so_few(3, 25.5), -17.456276437464);
        close(ln_so_few(40, 400.0), -270.557004023083);
        close(ln_so_few(2, 900.0), -887.086137897173);
        close(ln_so_many(9, 10, 0.15), -14.916520543029);
        close(ln_so_many(4, 4, 0.2), -6.437751649736);
        close(ln_so_many(300, 1000, 0.1), -156.958020993738);
        close(ln_so_many(1, 3, 0.25), -0.547965170715);
        assert_eq!(ln_so_few(9, 8.0), 0.0);
        assert_eq!(ln_so_many(1, 10, 0.5), 0.0);
        close(ln_factorial(19), (2..20).map(f64::from).map(f64::ln).sum());
        close(ln_factorial(20), (2..21).map(f64::from).map(f64::ln).sum());
    }

    #[test]
    fn says_what_is_unusual() {
        // Ring positions 0 and 10 are far apart.
        let mut ring = ring(200, 5, 3);
        let odd = Search::default().run(&ring.graph, &ring.group);
        let link = odd.links[0];
        let is_pair = |l: &&OddLink| {
            let groups = |ends: [u32; 2]| ends.map(|n| ring.group[n as usize]);
            let ([a, b], c) = (groups(link.ends), groups(l.ends));
            c == [a, b] || c == [b, a]
        };
        assert_eq!(
            odd.links.iter().filter(is_pair).count(),
            link.links as usize
        );
        assert!(link.usual > link.links as f64 * 4.0);
        let node = odd.nodes[0];
        assert!(node.outside <= node.links && node.usual < 0.5);
        assert!(node.mostly.0 != NONE && node.mostly.1 >= 1);
        // Doubling links back changes nothing.
        let mut links = ring.graph.links().to_vec();
        links.extend(ring.graph.links().iter().map(|&[a, b]| [b, a]));
        let twice = Graph::new(ring.graph.node_count(), links).unwrap();
        assert_eq!(Search::default().run(&twice, &ring.group), odd);
        // Without groups there's nothing to compare.
        ring.group.fill(NONE);
        assert_eq!(
            Search::default().run(&ring.graph, &ring.group),
            Odd::default()
        );
    }

    #[test]
    fn copes_with_little() {
        let run = |nodes, links: &[[u32; 2]], group: &[u32]| {
            let graph = Graph::new(nodes, links.to_vec()).unwrap();
            Search::default().run(&graph, group)
        };
        assert_eq!(run(0, &[], &[]), Odd::default());
        assert_eq!(run(2, &[[0, 1]], &[0, 1]), Odd::default());
        assert_eq!(
            run(3, &[[0, 0], [0, 1], [1, 2]], &[0, NONE, 0]),
            Odd::default()
        );
    }
}
