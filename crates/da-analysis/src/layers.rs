//! Sorts a network of dependencies into layers, finds what goes in circles, and
//! says what hangs on what.
//!
//! Nodes that need each other, directly or in a longer circle, can't be put in
//! any order. They're taken as one until the layers are known, and then share one.

use da_core::Graph;
use rayon::prelude::*;

/// How many nodes are followed at once: one bit for each.
const TOGETHER: usize = 512;
/// The whole numbers that hold those bits.
const WORDS: usize = TOGETHER / 64;

/// Which way the links of a network of dependencies point.
#[derive(Clone, Copy, Debug)]
pub struct Dependencies<'a> {
    /// The nodes and their links.
    pub graph: &'a Graph,
    /// Only the first this many links count. The rest aren't dependencies.
    pub links: usize,
    /// Links lead from what's needed to what needs it, instead of the other way.
    pub reversed: bool,
}

/// A way to follow dependencies.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Toward {
    /// From a node to what it needs.
    Needs,
    /// From a node to what needs it.
    NeededBy,
}

/// The layers of a network of dependencies.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Layers {
    /// Each node's layer. Those in layer 0 need nothing, and every other is one
    /// above the highest that it needs. `None` for nodes without dependencies in
    /// either direction.
    pub layer: Vec<Option<u32>>,
    /// How many nodes each needs, directly or through others.
    pub needs: Vec<u32>,
    /// How many nodes need each, directly or through others.
    pub needed_by: Vec<u32>,
    /// Groups of nodes that all need each other, largest first.
    pub cycles: Vec<Vec<u32>>,
}

impl<'a> Dependencies<'a> {
    /// The nodes that `node` needs, or that need it. May repeat, and include it.
    pub(crate) fn next(self, node: u32, toward: Toward) -> impl Iterator<Item = u32> + 'a {
        let is_forward = (toward == Toward::Needs) != self.reversed;
        let (links, far) = match is_forward {
            true => (self.graph.outgoing(node), 1),
            false => (self.graph.incoming(node), 0),
        };
        let real = links.iter().filter(move |&&l| (l as usize) < self.links);
        real.map(move |&l| self.graph.links()[l as usize][far])
    }

    /// Everything that `node` needs, or that needs it, directly or through others.
    /// Says for each node whether it's one of them. The node itself isn't.
    pub fn reach(self, node: u32, toward: Toward) -> Vec<bool> {
        let mut found = vec![false; self.graph.node_count() as usize];
        found[node as usize] = true;
        let mut open = vec![node];
        while let Some(at) = open.pop() {
            for next in self.next(at, toward) {
                if !found[next as usize] {
                    found[next as usize] = true;
                    open.push(next);
                }
            }
        }
        found[node as usize] = false;
        found
    }

    /// Nodes that all need each other, largest group first.
    pub fn cycles(self) -> Vec<Vec<u32>> {
        cycles(self.rings())
    }

    /// How many separate pieces of work [`Self::layers`] has.
    pub fn steps(self) -> u32 {
        1 + 2 * self.graph.node_count().div_ceil(TOGETHER as u32)
    }

    /// Sort the nodes into layers. `step` is called after each piece of work, from any thread;
    /// return `false` to give up, and get `None`.
    pub fn layers(self, step: impl Fn() -> bool + Sync) -> Option<Layers> {
        let count = self.graph.node_count() as usize;
        let rings = self.rings();
        let mut ring_of = vec![0u32; count];
        for (ring, i) in rings.iter().zip(0..) {
            ring.iter().for_each(|&n| ring_of[n as usize] = i);
        }
        // What each ring needs, without repeats. Rings come after all they need.
        let needs: Vec<Vec<u32>> = rings
            .iter()
            .zip(0..)
            .map(|(ring, i)| {
                let far = ring.iter().flat_map(|&n| self.next(n, Toward::Needs));
                let mut needs: Vec<u32> = far.map(|n| ring_of[n as usize]).collect();
                needs.sort_unstable();
                needs.dedup();
                needs.retain(|&r| r != i);
                needs
            })
            .collect();
        let mut needed_by = vec![Vec::new(); rings.len()];
        for (needs, i) in needs.iter().zip(0..) {
            needs.iter().for_each(|&r| needed_by[r as usize].push(i));
        }

        let mut height = vec![0u32; rings.len()];
        for (i, needs) in needs.iter().enumerate() {
            let highest = needs.iter().map(|&r| height[r as usize] + 1).max();
            height[i] = highest.unwrap_or(0);
        }
        if !step() {
            return None;
        }
        let up: Vec<usize> = (0..rings.len()).collect();
        let down: Vec<usize> = up.iter().rev().copied().collect();
        let below = totals(&rings, &needs, &up, &step)?;
        let above = totals(&rings, &needed_by, &down, &step)?;

        let is_in = |n: u32| {
            let mut near = self
                .next(n, Toward::Needs)
                .chain(self.next(n, Toward::NeededBy));
            near.any(|other| other != n)
        };
        let of = |values: &[u32]| ring_of.iter().map(|&r| values[r as usize]).collect();
        Some(Layers {
            layer: ring_of
                .iter()
                .zip(0..)
                .map(|(&r, n)| is_in(n).then_some(height[r as usize]))
                .collect(),
            needs: of(&below),
            needed_by: of(&above),
            cycles: cycles(rings),
        })
    }

    /// All nodes, grouped with those they go in circles with; most are alone. Each
    /// group comes after everything it needs (Tarjan's method).
    fn rings(self) -> Vec<Vec<u32>> {
        const NEVER: u32 = u32::MAX;
        let count = self.graph.node_count() as usize;
        // When each node was first reached, and the earliest node still waiting
        // for a group that can be reached from it.
        let mut reached = vec![NEVER; count];
        let mut earliest = vec![NEVER; count];
        let mut is_waiting = vec![false; count];
        let mut waiting = Vec::new();
        let mut rings = Vec::new();
        let mut clock = 0;
        // The way down, as a list: calling a function for every step could run
        // out of stack.
        let mut way = Vec::new();
        for start in 0..count as u32 {
            if reached[start as usize] != NEVER {
                continue;
            }
            way.push((start, self.next(start, Toward::Needs)));
            while let Some((node, needs)) = way.last_mut() {
                let (node, n) = (*node, *node as usize);
                if reached[n] == NEVER {
                    (reached[n], earliest[n]) = (clock, clock);
                    clock += 1;
                    is_waiting[n] = true;
                    waiting.push(node);
                }
                if let Some(next) = needs.next() {
                    let o = next as usize;
                    if reached[o] == NEVER {
                        way.push((next, self.next(next, Toward::Needs)));
                    } else if is_waiting[o] {
                        earliest[n] = earliest[n].min(reached[o]);
                    }
                    continue;
                }
                way.pop();
                if let Some((before, _)) = way.last() {
                    let b = *before as usize;
                    earliest[b] = earliest[b].min(earliest[n]);
                }
                if earliest[n] == reached[n] {
                    // Everything reached since then goes around and comes back.
                    let from = waiting.iter().rposition(|&w| w == node);
                    let mut ring = waiting.split_off(from.expect("it's still waiting"));
                    ring.iter().for_each(|&w| is_waiting[w as usize] = false);
                    ring.sort_unstable();
                    rings.push(ring);
                }
            }
        }
        rings
    }
}

/// Only the groups of more than one, largest first.
fn cycles(mut rings: Vec<Vec<u32>>) -> Vec<Vec<u32>> {
    rings.retain(|r| r.len() > 1);
    rings.sort_by_key(|r| (std::cmp::Reverse(r.len()), r[0]));
    rings
}

/// How many nodes each ring leads to, directly or through others, for a node in
/// it. `order` has every ring after all of its `next`.
///
/// Counting them one by one would take far too long, and adding up what's next
/// would count shared ones twice. So many nodes are followed at once, each as one
/// bit, which rings hand on to whatever comes after them.
fn totals(
    rings: &[Vec<u32>],
    next: &[Vec<u32>],
    order: &[usize],
    step: &(impl Fn() -> bool + Sync),
) -> Option<Vec<u32>> {
    // Every node gets a bit, with those of a ring side by side.
    let mut first = vec![0];
    for ring in rings {
        first.push(first[first.len() - 1] + ring.len());
    }
    let count = first[rings.len()];
    // Rust: `reduce` joins the threads' answers two at a time. Adding whole numbers
    // gives the same in any order.
    let add = |a: Option<Vec<u32>>, b: Option<Vec<u32>>| {
        let (mut a, b) = (a?, b?);
        a.iter_mut().zip(b).for_each(|(a, b)| *a += b);
        Some(a)
    };
    let batches = count.div_ceil(TOGETHER);
    // A few long stretches, so there are few lists to add up.
    let stretch = batches.div_ceil(32).max(1);
    let sums = (0..batches.div_ceil(stretch)).into_par_iter().map(|s| {
        let mut sums = vec![0u32; rings.len()];
        let mut bits = vec![[0u64; WORDS]; rings.len()];
        for batch in s * stretch..((s + 1) * stretch).min(batches) {
            let (from, to) = (batch * TOGETHER, (batch + 1) * TOGETHER);
            for &ring in order {
                let mut mine = [0u64; WORDS];
                for &other in &next[ring] {
                    let theirs = &bits[other as usize];
                    mine.iter_mut().zip(theirs).for_each(|(m, t)| *m |= t);
                }
                for bit in first[ring].max(from)..first[ring + 1].min(to) {
                    mine[(bit - from) / 64] |= 1 << ((bit - from) % 64);
                }
                sums[ring] += mine.iter().map(|m| m.count_ones()).sum::<u32>();
                bits[ring] = mine;
            }
            if !step() {
                return None;
            }
        }
        Some(sums)
    });
    let sums = sums.reduce(|| Some(vec![0; rings.len()]), add)?;
    // A node doesn't count itself.
    Some(sums.into_iter().map(|s| s - 1).collect())
}

#[cfg(test)]
mod tests {
    use da_core::generate::Planted;

    use super::*;

    fn all(graph: &Graph) -> Dependencies<'_> {
        Dependencies {
            graph,
            links: graph.links().len(),
            reversed: false,
        }
    }

    fn layers(graph: &Graph) -> Layers {
        all(graph).layers(|| true).unwrap()
    }

    #[test]
    fn sorts_by_the_longest_way_down() {
        // An app needs a library and a tool; both need a base; 5 is apart.
        let g = Graph::new(6, vec![[0, 1], [0, 2], [1, 2], [2, 3], [0, 3], [4, 3]]).unwrap();
        let found = layers(&g);
        assert_eq!(
            found.layer,
            [Some(3), Some(2), Some(1), Some(0), Some(1), None]
        );
        assert_eq!(found.needs, [3, 2, 1, 0, 1, 0]);
        assert_eq!(found.needed_by, [0, 1, 2, 4, 0, 0]);
        assert!(found.cycles.is_empty());
        assert_eq!(
            all(&g).reach(2, Toward::Needs),
            [false, false, false, true, false, false]
        );
        assert_eq!(
            all(&g).reach(2, Toward::NeededBy),
            [true, true, false, false, false, false]
        );
    }

    #[test]
    fn a_cycle_shares_a_layer() {
        // 0 needs the ring 1, 2, 3, which needs 4. 5 needs itself, which is no ring.
        let links = vec![[0, 1], [1, 2], [2, 3], [3, 1], [2, 4], [5, 5], [5, 4]];
        let g = Graph::new(6, links).unwrap();
        let found = layers(&g);
        let expected = [2, 1, 1, 1, 0, 1].map(Some);
        assert_eq!(found.layer, expected);
        assert_eq!(found.cycles, [[1, 2, 3]]);
        assert_eq!(found.needs, [4, 3, 3, 3, 0, 1]);
        assert_eq!(found.needed_by, [0, 3, 3, 3, 5, 0]);
    }

    #[test]
    fn can_turn_around_and_leave_links_out() {
        let g = Graph::new(4, vec![[0, 1], [1, 2], [2, 3], [3, 0]]).unwrap();
        // Without the last link it isn't a circle.
        let some = Dependencies {
            links: 3,
            ..all(&g)
        };
        let found = some.layers(|| true).unwrap();
        assert_eq!(found.layer, [3, 2, 1, 0].map(Some));
        let turned = Dependencies {
            reversed: true,
            ..some
        };
        let found = turned.layers(|| true).unwrap();
        assert_eq!(found.layer, [0, 1, 2, 3].map(Some));
        assert_eq!(found.needs, [0, 1, 2, 3]);
        assert_eq!(all(&g).cycles(), [[0, 1, 2, 3]]);
        assert!(some.cycles().is_empty());
    }

    /// Compares with following the links from every node in turn, in networks
    /// with few and with many circles.
    #[test]
    fn counts_are_what_is_really_reached() {
        for (seed, links) in [(1, 700), (2, 1_000), (3, 1_400), (4, 4_000)] {
            // More nodes than are followed at once.
            let planted = Planted {
                nodes: 1_100,
                links,
                communities: 8,
                seed,
                ..Planted::default()
            };
            let g = planted.generate().unwrap().graph;
            let found = layers(&g);
            let needs: Vec<Vec<bool>> = (0..1_100)
                .map(|n| all(&g).reach(n, Toward::Needs))
                .collect();
            let total = |r: &[bool]| r.iter().filter(|b| **b).count() as u32;
            let mut ring = vec![None; 1_100];
            for (i, cycle) in found.cycles.iter().enumerate() {
                cycle.iter().for_each(|&n| ring[n as usize] = Some(i));
            }
            for n in 0..1_100u32 {
                let i = n as usize;
                assert_eq!(found.needs[i], total(&needs[i]));
                let back = all(&g).reach(n, Toward::NeededBy);
                assert_eq!(found.needed_by[i], total(&back));
                for o in 0..1_100 {
                    assert_eq!(back[o], needs[o][i]);
                    let is_round = needs[i][o] && needs[o][i];
                    assert_eq!(is_round, o != i && ring[i].is_some() && ring[i] == ring[o]);
                }
            }
            for &[a, b] in g.links() {
                let [upper, lower] = [a, b].map(|n| found.layer[n as usize].unwrap());
                let is_round = needs[b as usize][a as usize];
                assert!(if is_round {
                    upper == lower
                } else {
                    upper > lower
                });
            }
        }
    }

    #[test]
    fn a_long_chain_is_no_problem() {
        let count = 50_000;
        let g = Graph::new(count, (1..count).map(|n| [n - 1, n]).collect()).unwrap();
        let found = layers(&g);
        assert_eq!(found.layer[0], Some(count - 1));
        assert_eq!(found.needs[0], count - 1);
        assert_eq!(found.needed_by[count as usize - 1], count - 1);
    }

    #[test]
    fn copes_with_nothing_and_can_be_stopped() {
        assert!(layers(&Graph::new(0, vec![]).unwrap()).layer.is_empty());
        let g = Graph::new(2, vec![[0, 1]]).unwrap();
        assert_eq!(all(&g).layers(|| false), None);
        let steps = std::sync::atomic::AtomicU32::new(0);
        let g = Graph::new(1_300, vec![[0, 1]]).unwrap();
        let count = || steps.fetch_add(1, std::sync::atomic::Ordering::Relaxed) < 100;
        assert!(all(&g).layers(count).is_some());
        assert_eq!(steps.into_inner(), all(&g).steps());
    }
}
