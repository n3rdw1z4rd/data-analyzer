//! Finds communities: groups of nodes with more links between them than chance
//! would give.
//!
//! This is the Leiden method (Traag, Waltman and van Eck, 2019). Nodes move to
//! whichever neighbouring group suits them best, groups become the nodes of a
//! smaller network, and so on until nothing improves. Unlike the older Louvain
//! method, no community can come out in unconnected pieces.
//!
//! The result depends on the order nodes are looked at. So it's repeated from
//! other random starts: groups that come back every time are certain, and groups
//! that change are not.

use std::collections::{HashMap, VecDeque};

use da_core::hash::purpose;
use da_core::{Graph, Kind, Network, Pcg32, Summary, Values};
use rayon::prelude::*;

const ORDER: u64 = purpose("community order");
const SHUFFLE: u64 = purpose("shuffled links");

/// For nodes that aren't in a community.
pub const NONE: u32 = u32::MAX;
/// Improvements smaller than this are rounding errors.
const TINY: f64 = 1e-10;
/// Most times a finished answer is taken apart and improved.
const MOST_ROUNDS: usize = 10;

/// How to look for communities.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Search {
    /// Higher finds more, smaller communities; lower finds fewer, larger ones.
    pub detail: f64,
    /// How many random starts to try. More make the certainty more exact.
    pub starts: u32,
    /// How many times to try it on shuffled links, to compare with.
    pub shuffles: u32,
    /// The same seed gives the same answer on every computer.
    pub seed: u64,
}

impl Default for Search {
    fn default() -> Self {
        Self {
            detail: 1.0,
            starts: 10,
            shuffles: 3,
            seed: 1,
        }
    }
}

/// The communities of a network.
#[derive(Clone, Debug, PartialEq)]
pub struct Communities {
    /// Each node's community, counting from 0 for the largest. [`NONE`] for nodes
    /// that are on their own.
    pub of: Vec<u32>,
    /// How much of its community each node keeps when the search is repeated,
    /// from 0 to 1.
    pub certainty: Vec<f32>,
    /// How many nodes each community has.
    pub sizes: Vec<u32>,
    /// How much more is linked inside communities than chance would give, up to
    /// 1. This is called modularity.
    pub score: f64,
    /// The average score after shuffling the links. Even those have some groups
    /// by chance, so only a score well above this means something.
    pub shuffled: f64,
}

impl Search {
    /// How many separate pieces of work there are.
    pub fn steps(&self) -> u32 {
        self.starts.max(1) + self.shuffles
    }

    /// Find the communities. Links count both ways, and stronger ones count for
    /// more. `step` is called after each piece of work, from any thread; return
    /// `false` to give up, and get `None`.
    pub fn run(&self, network: &Network, step: impl Fn() -> bool + Sync) -> Option<Communities> {
        let count = network.graph.node_count() as usize;
        let web = Web::new(&network.graph, &network.strength);
        // Rust: `collect` into an `Option` stops at the first `None`.
        let runs: Option<Vec<Found>> = (0..self.starts.max(1))
            .into_par_iter()
            .map(|start| {
                let found = self.once(&web, start);
                step().then_some(found)
            })
            .collect();
        let runs = runs?;
        let shuffled: Option<Vec<f64>> = (0..self.shuffles)
            .into_par_iter()
            .map(|n| {
                let found = self.once(&self.shuffle(network, n), n);
                step().then_some(found.score)
            })
            .collect();
        let shuffled = shuffled?;

        // The first of the best, so it doesn't depend on which finished first.
        let mut best = 0;
        for (i, run) in runs.iter().enumerate() {
            if run.fit > runs[best].fit + TINY {
                best = i;
            }
        }
        let (of, sizes) = by_size(&runs[best].groups);
        let mut certainty = vec![0.0f64; count];
        let others = runs.iter().enumerate().filter(|(i, _)| *i != best);
        for (_, other) in others {
            add_overlap(&runs[best].groups, &other.groups, &mut certainty);
        }
        let repeats = runs.len() - 1;
        let certainty = certainty
            .iter()
            .zip(&of)
            .map(|(sum, &c)| match (c, repeats) {
                (NONE, _) => 0.0,
                (_, 0) => 1.0,
                _ => (sum / repeats as f64) as f32,
            });
        Some(Communities {
            certainty: certainty.collect(),
            of,
            sizes,
            score: runs[best].score,
            shuffled: shuffled.iter().sum::<f64>() / shuffled.len().max(1) as f64,
        })
    }

    /// One search from a random start.
    fn once(&self, web: &Web, start: u32) -> Found {
        let mut rng = Pcg32::keyed(self.seed, ORDER, &[start as u64]);
        let mut groups: Vec<u32> = (0..web.len() as u32).collect();
        let mut score = web.score(&groups, self.detail);
        for _ in 0..MOST_ROUNDS {
            let better = improve(web, &groups, self.detail, &mut rng);
            let new_score = web.score(&better, self.detail);
            if new_score <= score + TINY {
                break;
            }
            (groups, score) = (better, new_score);
        }
        let groups = in_one_piece(web, &groups);
        Found {
            fit: web.score(&groups, self.detail),
            score: web.score(&groups, 1.0),
            groups,
        }
    }

    /// The same nodes with as many links each, but to random others.
    fn shuffle(&self, network: &Network, n: u32) -> Web {
        let mut rng = Pcg32::keyed(self.seed, SHUFFLE, &[n as u64]);
        let links = network.graph.links();
        // All ends in one bag, drawn in pairs.
        let mut ends: Vec<u32> = links.iter().flatten().copied().collect();
        shuffle(&mut ends, &mut rng);
        let links = ends.as_chunks::<2>().0.iter().copied();
        let graph = Graph::new(network.graph.node_count(), links.collect());
        Web::new(&graph.expect("the same nodes"), &network.strength)
    }
}

/// What one search found.
struct Found {
    /// Each node's group.
    groups: Vec<u32>,
    /// How good the groups are at the level of detail asked for.
    fit: f64,
    /// The same at the usual level, 1, to compare with other searches.
    score: f64,
}

/// A network where links have weights but no direction.
struct Web {
    /// Node `n`'s neighbours are at `offsets[n]..offsets[n + 1]`.
    offsets: Vec<usize>,
    neighbours: Vec<(u32, f64)>,
    /// The weight of each node's links to itself.
    own: Vec<f64>,
    /// The weight of all of a node's links. Those to itself count twice, once for
    /// each end.
    weight: Vec<f64>,
    /// All of `weight` together.
    total: f64,
}

impl Web {
    fn new(graph: &Graph, strength: &[f32]) -> Self {
        // If no link has any strength, they're all as good as each other.
        let is_flat = strength.iter().all(|s| *s <= 0.0);
        let weight = |id: usize| if is_flat { 1.0 } else { strength[id] as f64 };
        let links = graph.links().iter().enumerate();
        Self::from_links(
            graph.node_count() as usize,
            links.map(|(id, &[a, b])| (a, b, weight(id))),
        )
    }

    fn from_links(count: usize, links: impl Iterator<Item = (u32, u32, f64)> + Clone) -> Self {
        let mut own = vec![0.0; count];
        let mut offsets = vec![0; count + 1];
        for (a, b, weight) in links.clone() {
            if a == b {
                own[a as usize] += weight;
            } else {
                offsets[a as usize + 1] += 1;
                offsets[b as usize + 1] += 1;
            }
        }
        for i in 1..offsets.len() {
            offsets[i] += offsets[i - 1];
        }
        let mut next = offsets.clone();
        let mut neighbours = vec![(0, 0.0); offsets[count]];
        for (a, b, weight) in links.filter(|(a, b, _)| a != b) {
            for (from, to) in [(a, b), (b, a)] {
                neighbours[next[from as usize]] = (to, weight);
                next[from as usize] += 1;
            }
        }
        let weight: Vec<f64> = (0..count)
            .map(|n| {
                let around = &neighbours[offsets[n]..offsets[n + 1]];
                2.0 * own[n] + around.iter().map(|(_, w)| w).sum::<f64>()
            })
            .collect();
        Self {
            total: weight.iter().sum(),
            offsets,
            neighbours,
            own,
            weight,
        }
    }

    fn len(&self) -> usize {
        self.own.len()
    }

    fn around(&self, node: u32) -> &[(u32, f64)] {
        &self.neighbours[self.offsets[node as usize]..self.offsets[node as usize + 1]]
    }

    /// The modularity of these groups: the share of links inside them, less what
    /// chance would give.
    fn score(&self, groups: &[u32], detail: f64) -> f64 {
        if self.total <= 0.0 {
            return 0.0;
        }
        let count = groups.iter().max().map_or(0, |g| *g as usize + 1);
        let mut weight = vec![0.0; count];
        let mut inside = 0.0;
        for (node, &group) in groups.iter().enumerate() {
            weight[group as usize] += self.weight[node];
            inside += 2.0 * self.own[node];
            for &(other, w) in self.around(node as u32) {
                if groups[other as usize] == group {
                    inside += w;
                }
            }
        }
        let chance: f64 = weight.iter().map(|w| (w / self.total).powi(2)).sum();
        inside / self.total - detail * chance
    }

    /// The network of groups: each group becomes a node.
    fn merge(&self, groups: &[u32], count: usize) -> Self {
        // Go through the nodes group by group, adding up links to each other one.
        let members = members(groups, count);
        let mut to = Tally::new(count);
        let mut links = Vec::new();
        for (group, nodes) in members.iter().enumerate() {
            let mut own = 0.0;
            for &node in nodes {
                own += self.own[node as usize];
                for &(other, weight) in self.around(node) {
                    to.add(groups[other as usize], weight);
                }
            }
            for &other in &to.seen {
                let weight = to.sum[other as usize];
                // Every link is seen from both ends. Keep it once.
                if other as usize == group {
                    own += weight / 2.0;
                } else if other as usize > group {
                    links.push((group as u32, other, weight));
                }
            }
            to.clear();
            links.push((group as u32, group as u32, own));
        }
        Self::from_links(count, links.into_iter())
    }
}

/// Adds up weights per group, and clears quickly.
struct Tally {
    sum: Vec<f64>,
    is_seen: Vec<bool>,
    /// The groups with a sum, in the order they came.
    seen: Vec<u32>,
}

impl Tally {
    fn new(count: usize) -> Self {
        Self {
            sum: vec![0.0; count],
            is_seen: vec![false; count],
            seen: Vec::new(),
        }
    }

    fn add(&mut self, group: u32, weight: f64) {
        let g = group as usize;
        if !self.is_seen[g] {
            self.is_seen[g] = true;
            self.seen.push(group);
        }
        self.sum[g] += weight;
    }

    fn clear(&mut self) {
        for group in self.seen.drain(..) {
            self.sum[group as usize] = 0.0;
            self.is_seen[group as usize] = false;
        }
    }
}

/// The nodes of each group, in order.
fn members(groups: &[u32], count: usize) -> Vec<Vec<u32>> {
    let mut members = vec![Vec::new(); count];
    for (node, &group) in groups.iter().enumerate() {
        members[group as usize].push(node as u32);
    }
    members
}

/// Number groups from 0 without gaps, in order of their first node. Returns how
/// many there are.
fn renumber(groups: &mut [u32]) -> usize {
    let most = groups.iter().max().map_or(0, |g| *g as usize + 1);
    let mut names = vec![NONE; most];
    let mut count = 0;
    for group in groups {
        let name = &mut names[*group as usize];
        if *name == NONE {
            *name = count;
            count += 1;
        }
        *group = *name;
    }
    count as usize
}

/// Put things in random order.
fn shuffle<T>(items: &mut [T], rng: &mut Pcg32) {
    for i in (1..items.len()).rev() {
        items.swap(i, rng.below(i as u32 + 1) as usize);
    }
}

/// One full round of Leiden, starting from `groups`.
fn improve(web: &Web, groups: &[u32], detail: f64, rng: &mut Pcg32) -> Vec<u32> {
    // Each node's place in the network of groups, which shrinks as we go.
    let mut place: Vec<u32> = (0..web.len() as u32).collect();
    let mut groups = groups.to_vec();
    let mut smaller: Option<Web> = None;
    loop {
        let now = smaller.as_ref().unwrap_or(web);
        move_nodes(now, &mut groups, detail, rng);
        let count = renumber(&mut groups);
        if count == now.len() {
            // Every group is a single node here, so there's nothing left to join.
            return place.iter().map(|&p| groups[p as usize]).collect();
        }
        // Groups can have weak spots. So don't merge them whole, but in parts that
        // are well connected; those can still go separate ways later.
        let mut parts = refine(now, &groups, count, detail, rng);
        let mut part_count = renumber(&mut parts);
        if part_count == now.len() {
            // Nothing would get smaller, and this would never end.
            parts.copy_from_slice(&groups);
            part_count = count;
        }
        let mut next_groups = vec![0; part_count];
        for (&part, &group) in parts.iter().zip(&groups) {
            next_groups[part as usize] = group;
        }
        let next = now.merge(&parts, part_count);
        place.iter_mut().for_each(|p| *p = parts[*p as usize]);
        groups = next_groups;
        smaller = Some(next);
    }
}

/// Move nodes to better groups until none wants to move.
fn move_nodes(web: &Web, groups: &mut [u32], detail: f64, rng: &mut Pcg32) {
    let count = web.len();
    let mut weight = vec![0.0; count];
    let mut size = vec![0u32; count];
    for (node, &group) in groups.iter().enumerate() {
        weight[group as usize] += web.weight[node];
        size[group as usize] += 1;
    }
    let mut empty: Vec<u32> = (0..count as u32)
        .filter(|&g| size[g as usize] == 0)
        .collect();
    let mut order: Vec<u32> = (0..count as u32).collect();
    shuffle(&mut order, rng);
    let mut queue = VecDeque::from(order);
    let mut is_queued = vec![true; count];
    let mut to = Tally::new(count);
    let share = detail / web.total.max(f64::MIN_POSITIVE);
    while let Some(node) = queue.pop_front() {
        let n = node as usize;
        is_queued[n] = false;
        let old = groups[n];
        for &(other, w) in web.around(node) {
            to.add(groups[other as usize], w);
        }
        // Take it out first, so it isn't compared with itself.
        weight[old as usize] -= web.weight[n];
        size[old as usize] -= 1;
        let gain = |group: u32| {
            let chance = share * web.weight[n] * weight[group as usize];
            to.sum[group as usize] - chance
        };
        let mut best = (old, gain(old));
        for &group in &to.seen {
            let gain = gain(group);
            if gain > best.1 + TINY {
                best = (group, gain);
            }
        }
        // It may be better off alone, which gains nothing and costs nothing.
        if best.1 < -TINY
            && size[old as usize] > 0
            && let Some(alone) = empty.pop()
        {
            best = (alone, 0.0);
        }
        to.clear();
        let new = best.0;
        weight[new as usize] += web.weight[n];
        size[new as usize] += 1;
        if new == old {
            continue;
        }
        if size[old as usize] == 0 {
            empty.push(old);
        }
        groups[n] = new;
        // Its neighbours may see things differently now.
        for &(other, _) in web.around(node) {
            if groups[other as usize] != new && !is_queued[other as usize] {
                is_queued[other as usize] = true;
                queue.push_back(other);
            }
        }
    }
}

/// Split each group into parts whose nodes are well connected to each other.
fn refine(web: &Web, groups: &[u32], count: usize, detail: f64, rng: &mut Pcg32) -> Vec<u32> {
    let share = detail / web.total.max(f64::MIN_POSITIVE);
    // Everyone starts alone.
    let mut parts: Vec<u32> = (0..web.len() as u32).collect();
    let mut size = vec![1u32; web.len()];
    let mut weight = web.weight.clone();
    // The weight of links from each part to the rest of its group.
    let mut to_rest: Vec<f64> = (0..web.len() as u32)
        .map(|node| {
            let same = |other: u32| groups[other as usize] == groups[node as usize];
            let around = web.around(node).iter();
            around
                .filter(|(other, _)| same(*other))
                .map(|(_, w)| w)
                .sum()
        })
        .collect();
    let mut to = Tally::new(web.len());
    for mut nodes in members(groups, count) {
        let all: f64 = nodes.iter().map(|&n| web.weight[n as usize]).sum();
        // At least as well linked to the rest of the group as chance would give.
        let is_well_linked =
            |rest: f64, weight: f64| rest >= share * weight * (all - weight) - TINY;
        shuffle(&mut nodes, rng);
        for node in nodes {
            let n = node as usize;
            // Only those still alone may join a part. That keeps parts connected.
            let mine = parts[n] as usize;
            if size[mine] != 1 || !is_well_linked(to_rest[mine], weight[mine]) {
                continue;
            }
            for &(other, w) in web.around(node) {
                if groups[other as usize] == groups[n] {
                    to.add(parts[other as usize], w);
                }
            }
            let mut best = (mine, 0.0);
            for &part in &to.seen {
                let p = part as usize;
                let gain = to.sum[p] - share * web.weight[n] * weight[p];
                if p != mine && gain > best.1 + TINY && is_well_linked(to_rest[p], weight[p]) {
                    best = (p, gain);
                }
            }
            let new = best.0;
            if new != mine {
                // Links between the two are no longer links to the rest.
                to_rest[new] += to_rest[mine] - 2.0 * to.sum[new];
                weight[new] += weight[mine];
                size[new] += 1;
                size[mine] = 0;
                parts[n] = new as u32;
            }
            to.clear();
        }
    }
    parts
}

/// Split groups whose nodes aren't all connected inside the group. Leiden hardly
/// ever leaves any, and splitting those can only raise the score.
fn in_one_piece(web: &Web, groups: &[u32]) -> Vec<u32> {
    let mut pieces = vec![NONE; groups.len()];
    let mut count = 0;
    let mut open = Vec::new();
    for start in 0..groups.len() as u32 {
        if pieces[start as usize] != NONE {
            continue;
        }
        pieces[start as usize] = count;
        open.push(start);
        while let Some(node) = open.pop() {
            for &(other, _) in web.around(node) {
                let o = other as usize;
                if pieces[o] == NONE && groups[o] == groups[node as usize] {
                    pieces[o] = count;
                    open.push(other);
                }
            }
        }
        count += 1;
    }
    pieces
}

/// Number groups from the largest, leaving out nodes on their own. Also returns
/// the sizes.
fn by_size(groups: &[u32]) -> (Vec<u32>, Vec<u32>) {
    let count = groups.iter().max().map_or(0, |g| *g as usize + 1);
    let mut sizes = vec![0u32; count];
    groups.iter().for_each(|&g| sizes[g as usize] += 1);
    let mut order: Vec<u32> = (0..count as u32)
        .filter(|&g| sizes[g as usize] > 1)
        .collect();
    // Groups are numbered by their first node, which settles ties.
    order.sort_by_key(|&g| (std::cmp::Reverse(sizes[g as usize]), g));
    let mut names = vec![NONE; count];
    for (&group, name) in order.iter().zip(0..) {
        names[group as usize] = name;
    }
    let of = groups.iter().map(|&g| names[g as usize]).collect();
    (of, order.iter().map(|&g| sizes[g as usize]).collect())
}

/// For each node, add how alike its group in `a` is to its group in `b`: the
/// nodes in both, as a share of the nodes in either.
fn add_overlap(a: &[u32], b: &[u32], sums: &mut [f64]) {
    let count = |groups: &[u32]| groups.iter().max().map_or(0, |g| *g as usize + 1);
    let (in_a, in_b) = (members(a, count(a)), members(b, count(b)));
    let mut both = Tally::new(in_b.len());
    for nodes in &in_a {
        nodes.iter().for_each(|&n| both.add(b[n as usize], 1.0));
        for &node in nodes {
            let group = b[node as usize] as usize;
            let either = (nodes.len() + in_b[group].len()) as f64 - both.sum[group];
            sums[node as usize] += both.sum[group] / either;
        }
        both.clear();
    }
}

/// A value most of a community has, and few others.
#[derive(Clone, Debug, PartialEq)]
pub struct Shared {
    /// Which column it's in.
    pub column: usize,
    /// The value itself.
    pub value: String,
    /// How much of the community has it, from 0 to 1.
    pub share: f64,
}

/// What sets each of `count` communities apart, if anything does: a value that at
/// least half its nodes have, and that's much rarer among all nodes. Looks at the
/// columns that sort nodes into groups, except those in `skip`.
pub fn typical(
    network: &Network,
    summaries: &[Summary],
    of: &[u32],
    count: usize,
    skip: &[usize],
) -> Vec<Option<Shared>> {
    let mut best: Vec<Option<(f64, Shared)>> = vec![None; count];
    let mut sizes = vec![0u32; count];
    let in_one = |c: &&u32| **c != NONE;
    of.iter()
        .filter(in_one)
        .for_each(|&c| sizes[c as usize] += 1);
    for (column, summary) in summaries.iter().enumerate() {
        let Values::Text(values) = &network.columns[column].values else {
            continue;
        };
        if summary.kind != Kind::Category || skip.contains(&column) {
            continue;
        }
        let mut everywhere: HashMap<&str, u32> = HashMap::new();
        let mut inside: HashMap<(u32, &str), u32> = HashMap::new();
        for (value, &c) in values.iter().zip(of).filter(|(v, _)| !v.is_empty()) {
            *everywhere.entry(value).or_default() += 1;
            if c != NONE {
                *inside.entry((c, value)).or_default() += 1;
            }
        }
        // Sorted, because a HashMap's own order changes from run to run.
        let mut inside: Vec<((u32, &str), u32)> = inside.into_iter().collect();
        inside.sort_unstable();
        for ((c, value), has) in inside {
            let share = has as f64 / sizes[c as usize] as f64;
            let excess = share - everywhere[value] as f64 / values.len() as f64;
            let best = &mut best[c as usize];
            let is_better = best.as_ref().is_none_or(|(most, _)| excess > *most);
            if share >= 0.5 && excess >= 0.2 && is_better {
                let value = value.to_string();
                *best = Some((
                    excess,
                    Shared {
                        column,
                        value,
                        share,
                    },
                ));
            }
        }
    }
    best.into_iter()
        .map(|b| b.map(|(_, shared)| shared))
        .collect()
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU32, Ordering};

    use da_core::generate::Planted;

    use super::*;

    /// Friendships in a karate club, the usual first test (Zachary, 1977).
    const KARATE: [[u32; 2]; 78] = [
        [0, 1],
        [0, 2],
        [0, 3],
        [0, 4],
        [0, 5],
        [0, 6],
        [0, 7],
        [0, 8],
        [0, 10],
        [0, 11],
        [0, 12],
        [0, 13],
        [0, 17],
        [0, 19],
        [0, 21],
        [0, 31],
        [1, 2],
        [1, 3],
        [1, 7],
        [1, 13],
        [1, 17],
        [1, 19],
        [1, 21],
        [1, 30],
        [2, 3],
        [2, 7],
        [2, 8],
        [2, 9],
        [2, 13],
        [2, 27],
        [2, 28],
        [2, 32],
        [3, 7],
        [3, 12],
        [3, 13],
        [4, 6],
        [4, 10],
        [5, 6],
        [5, 10],
        [5, 16],
        [6, 16],
        [8, 30],
        [8, 32],
        [8, 33],
        [9, 33],
        [13, 33],
        [14, 32],
        [14, 33],
        [15, 32],
        [15, 33],
        [18, 32],
        [18, 33],
        [19, 33],
        [20, 32],
        [20, 33],
        [22, 32],
        [22, 33],
        [23, 25],
        [23, 27],
        [23, 29],
        [23, 32],
        [23, 33],
        [24, 25],
        [24, 27],
        [24, 31],
        [25, 31],
        [26, 29],
        [26, 33],
        [27, 33],
        [28, 31],
        [28, 33],
        [29, 32],
        [29, 33],
        [30, 32],
        [30, 33],
        [31, 32],
        [31, 33],
        [32, 33],
    ];

    fn network(count: u32, links: &[[u32; 2]]) -> Network {
        Network {
            names: (0..count).map(|n| n.to_string()).collect(),
            strength: vec![1.0; links.len()],
            graph: Graph::new(count, links.to_vec()).unwrap(),
            columns: Vec::new(),
        }
    }

    fn planted(p: Planted) -> (Network, Vec<u32>) {
        let made = p.generate().unwrap();
        let mut network = network(p.nodes, made.graph.links());
        network.strength = made.strength;
        (network, made.community)
    }

    fn find(network: &Network, search: Search) -> Communities {
        search.run(network, || true).unwrap()
    }

    /// Gives nodes on their own a group each.
    fn apart(of: &[u32]) -> Vec<u32> {
        let mut next = of.iter().filter(|c| **c != NONE).max().map_or(0, |c| c + 1);
        let mut own = || {
            next += 1;
            next - 1
        };
        let groups = of.iter().map(|&c| if c == NONE { own() } else { c });
        groups.collect()
    }

    /// The share of nodes whose group is, on average, the same in both.
    fn agreement(a: &[u32], b: &[u32]) -> f64 {
        let mut sums = vec![0.0; a.len()];
        add_overlap(&apart(a), b, &mut sums);
        sums.iter().sum::<f64>() / a.len() as f64
    }

    #[test]
    fn scores_like_networkx() {
        let mut n = network(34, &KARATE);
        let halves: Vec<u32> = (0..34).map(|n| n / 17).collect();
        let score = |n: &Network, detail| Web::new(&n.graph, &n.strength).score(&halves, detail);
        assert!((score(&n, 1.0) - 0.243_261_012_491_781_75).abs() < 1e-12);
        for (i, s) in n.strength.iter_mut().enumerate() {
            *s = 1.0 + (i % 5) as f32 / 2.0;
        }
        assert!((score(&n, 1.0) - 0.240_466_689_707_899_94).abs() < 1e-12);
        assert!((score(&n, 2.0) + 0.260_166_944_208_795_55).abs() < 1e-12);
    }

    #[test]
    fn does_as_well_as_igraph() {
        let n = network(34, &KARATE);
        let found = find(&n, Search::default());
        // The best of 200 tries with igraph.
        assert!((found.score - 0.419_789_612_097_304_37).abs() < 1e-12);
        assert_eq!(found.sizes, [12, 11, 6, 5]);
        assert!(found.shuffled < found.score);
        // Half and twice the detail, where igraph's best have 2 and 7 groups.
        for (detail, groups, best) in [(0.5, 2, 0.621_794_871_794), (2.0, 7, 0.164_529_914_529)] {
            let search = Search {
                detail,
                ..Search::default()
            };
            let found = find(&n, search);
            assert_eq!(found.sizes.len(), groups);
            let score = Web::new(&n.graph, &n.strength).score(&found.of, detail);
            assert!((score - best).abs() < 1e-9, "{score}");
        }
    }

    #[test]
    fn finds_planted_communities() {
        let (n, truth) = planted(Planted {
            nodes: 3_000,
            links: 30_000,
            communities: 12,
            ..Planted::default()
        });
        let found = find(&n, Search::default());
        let right = agreement(&found.of, &truth);
        assert!(right > 0.95, "{right}");
        assert_eq!(found.sizes.len(), 12);
        assert!(found.sizes.is_sorted_by(|a, b| a >= b));
        let sure = found.certainty.iter().sum::<f32>() / 3_000.0;
        assert!(sure > 0.95, "{sure}");
        assert!(found.score > found.shuffled + 0.3);
    }

    #[test]
    fn is_unsure_when_there_is_nothing_to_find() {
        // Links between anyone at random.
        let (n, _) = planted(Planted {
            nodes: 1_000,
            links: 5_000,
            communities: 1,
            ..Planted::default()
        });
        let found = find(&n, Search::default());
        let sure = found.certainty.iter().sum::<f32>() / 1_000.0;
        assert!(sure < 0.5, "{sure}");
        assert!((found.score - found.shuffled).abs() < 0.03, "{found:?}");
    }

    #[test]
    fn communities_are_in_one_piece() {
        let (n, _) = planted(Planted {
            nodes: 2_000,
            links: 4_000,
            communities: 30,
            internal_percent: 60,
            ..Planted::default()
        });
        let found = find(&n, Search::default());
        let web = Web::new(&n.graph, &n.strength);
        let mut groups = apart(&found.of);
        renumber(&mut groups);
        assert_eq!(in_one_piece(&web, &groups), groups);
        // And no single node would rather be elsewhere.
        let mut moved = groups.clone();
        move_nodes(&web, &mut moved, 1.0, &mut Pcg32::new(1, 1));
        assert!(web.score(&moved, 1.0) - web.score(&groups, 1.0) < 1e-3);
    }

    #[test]
    fn splits_groups_in_pieces() {
        let n = network(5, &[[0, 1], [2, 3], [3, 4]]);
        let web = Web::new(&n.graph, &n.strength);
        assert_eq!(in_one_piece(&web, &[0, 0, 0, 0, 1]), [0, 0, 1, 1, 2]);
    }

    #[test]
    fn stronger_links_count_for_more() {
        // A ring of four, held together in pairs by its strong links.
        let mut n = network(4, &[[0, 1], [1, 2], [2, 3], [3, 0]]);
        n.strength = vec![9.0, 1.0, 9.0, 1.0];
        assert_eq!(find(&n, Search::default()).of, [0, 0, 1, 1]);
        n.strength = vec![1.0, 9.0, 1.0, 9.0];
        assert_eq!(find(&n, Search::default()).of, [0, 1, 1, 0]);
        // No strength at all means links are equal, not absent.
        n.strength = vec![0.0; 4];
        assert_eq!(find(&n, Search::default()).sizes.iter().sum::<u32>(), 4);
    }

    #[test]
    fn copes_with_odd_networks() {
        let none = find(&network(0, &[]), Search::default());
        assert!(none.of.is_empty() && none.sizes.is_empty());
        let alone = find(&network(3, &[]), Search::default());
        assert_eq!((alone.of, alone.score), (vec![NONE; 3], 0.0));
        // Links to itself, twice the same link, both ways, and a node without any.
        let odd = network(4, &[[0, 0], [0, 1], [0, 1], [1, 0], [2, 2]]);
        let found = find(&odd, Search::default());
        assert_eq!(found.of, [0, 0, NONE, NONE]);
        assert_eq!(found.certainty, [1.0, 1.0, 0.0, 0.0]);
    }

    #[test]
    fn gives_the_same_answer_every_time() {
        let n = network(34, &KARATE);
        let first = find(&n, Search::default());
        let one_thread = rayon::ThreadPoolBuilder::new()
            .num_threads(1)
            .build()
            .unwrap();
        assert_eq!(one_thread.install(|| find(&n, Search::default())), first);
    }

    #[test]
    fn can_be_stopped() {
        let n = network(34, &KARATE);
        let steps = AtomicU32::new(0);
        let search = Search::default();
        let count = || {
            steps.fetch_add(1, Ordering::Relaxed);
            true
        };
        assert!(search.run(&n, count).is_some());
        assert_eq!(steps.into_inner(), search.steps());
        assert!(search.run(&n, || false).is_none());
    }

    #[test]
    fn says_what_a_community_shares() {
        let mut n = network(8, &[]);
        let mut add = |name: &str, values: [&str; 8]| {
            n.columns.push(da_core::Column {
                name: name.into(),
                values: Values::Text(values.map(String::from).to_vec()),
            });
        };
        add("planet", ["earth"; 8]);
        add(
            "sea",
            ["red", "red", "red", "", "blue", "red", "blue", "red"],
        );
        add("land", ["x", "x", "x", "x", "y", "y", "z", "z"]);
        let summaries: Vec<Summary> = n.columns.iter().map(|c| c.values.summary()).collect();
        let of = [0, 0, 0, 0, 1, 1, NONE, NONE];
        let found = |skip: &[usize]| typical(&n, &summaries, &of, 2, skip);
        let land = |value: &str| {
            Some(Shared {
                column: 2,
                value: value.into(),
                share: 1.0,
            })
        };
        // Everyone is on earth, so that says nothing.
        assert_eq!(found(&[]), [land("x"), land("y")]);
        let sea = found(&[2]);
        assert_eq!(sea[0], None);
        assert_eq!(sea[1].as_ref().unwrap().value, "blue");
    }
}
