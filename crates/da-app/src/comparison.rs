//! Comparing the version being looked at with another.
//!
//! The network stays the one of the version being looked at, so everything found
//! in it is about that version. What only the other version has is a "ghost": it's
//! drawn too, but isn't part of the network.

use std::collections::HashMap;
use std::sync::Arc;

use da_analysis::communities::{Communities, Search};
use da_analysis::moves::{Moves, moves};
use da_core::compare::{Difference, Fate};
use da_core::{Comparison, History, Network};

/// A comparison with another version, always from the earlier to the later.
pub struct Compared {
    /// The other version.
    pub base: usize,
    /// What's different. Shared, to look at communities in the background.
    pub diff: Arc<Comparison>,
    /// Whether only the other version has each node.
    pub ghosts: Vec<bool>,
    /// Links that only the other version has.
    pub ghost_links: Vec<[u32; 2]>,
    /// Nodes that only the later one has, by name.
    pub appeared: Vec<u32>,
    /// Nodes that only the earlier one has, by name.
    pub gone: Vec<u32>,
    /// Nodes with other details, by name.
    pub updated: Vec<u32>,
    /// New links between nodes that both have. Others come with their node, which
    /// says enough.
    pub linked: Vec<[u32; 2]>,
    /// Links gone from between nodes that both have.
    pub unlinked: Vec<[u32; 2]>,
    /// Which links are different, and whether they're new.
    is_new: HashMap<[u32; 2], bool>,
    /// Which nodes changed communities, once that's been looked for.
    pub regrouped: Option<Regrouped>,
}

impl Compared {
    /// Compare version `now` with `base`.
    pub fn new(history: &History, now: usize, base: usize) -> Self {
        let diff = Comparison::new(history, now.min(base), now.max(base));
        let is_later = now >= base;
        let ghost = if is_later { Fate::Gone } else { Fate::Appeared };
        let ghost_links = match is_later {
            true => &diff.links_gone,
            false => &diff.links_added,
        };
        let stayed = |n: u32| matches!(diff.fates[n as usize], Fate::Same | Fate::Updated);
        let between = |links: &[[u32; 2]]| -> Vec<[u32; 2]> {
            let links = links.iter().copied();
            links
                .filter(|ends| ends.iter().all(|&n| stayed(n)))
                .collect()
        };
        let is_new = (diff.links_gone.iter().map(|&ends| (ends, false)))
            .chain(diff.links_added.iter().map(|&ends| (ends, true)));
        Self {
            base,
            ghosts: diff.fates.iter().map(|f| *f == ghost).collect(),
            ghost_links: ghost_links.clone(),
            appeared: diff.with_fate(Fate::Appeared),
            gone: diff.with_fate(Fate::Gone),
            updated: diff.with_fate(Fate::Updated),
            linked: between(&diff.links_added),
            unlinked: between(&diff.links_gone),
            is_new: is_new.collect(),
            regrouped: None,
            diff: Arc::new(diff),
        }
    }

    /// The network of the other version.
    pub fn other(&self, now: usize) -> &Network {
        match self.base < now {
            true => &self.diff.earlier,
            false => &self.diff.later,
        }
    }

    /// Whether a link is new, or gone, or neither.
    pub fn is_new(&self, ends: [u32; 2]) -> Option<bool> {
        self.is_new.get(&ends).copied()
    }

    /// The links that are different, and whether they're new. Those between nodes
    /// that stayed come first: nothing else tells about them.
    pub fn changed_links(&self) -> impl Iterator<Item = ([u32; 2], bool)> {
        let added = [&self.linked, &self.diff.links_added];
        let gone = [&self.unlinked, &self.diff.links_gone];
        // Those that come twice are drawn in the same place.
        [0, 1].into_iter().flat_map(move |i| {
            let new = added[i].iter().map(|&ends| (ends, true));
            new.chain(gone[i].iter().map(|&ends| (ends, false)))
        })
    }

    /// A detail that's different, in words.
    pub fn describe(&self, what: &Difference) -> String {
        let or_nothing = |text: &str| match text {
            "" => "nothing".to_string(),
            text => text.to_string(),
        };
        let column = &self.diff.later.columns[what.column].name;
        let (before, after) = (or_nothing(&what.before), or_nothing(&what.after));
        format!("{column}: {before} → {after}")
    }

    /// Whether anything is different at all.
    pub fn is_same(&self) -> bool {
        let nodes = self.appeared.len() + self.gone.len() + self.updated.len();
        nodes == 0 && self.is_new.is_empty() && self.diff.links_changed == 0
    }
}

/// How communities changed between the two versions.
pub struct Regrouped {
    /// Who moved.
    pub moves: Moves,
    /// What to call the communities of the earlier version.
    pub from: Vec<String>,
    /// What to call those of the later one. Those that continue an earlier one have
    /// its name.
    pub to: Vec<String>,
    /// Whether one of the versions hardly has communities, so that moves between
    /// them mean little.
    pub is_weak: bool,
}

impl Regrouped {
    /// Look for communities in both versions. Takes twice the steps of `search`.
    pub fn find(
        diff: &Comparison,
        search: Search,
        step: &(dyn Fn() -> bool + Sync),
    ) -> Option<Self> {
        let earlier = search.run(&diff.earlier, step)?;
        let later = search.run(&diff.later, step)?;
        // The same margin as the warning in the list of communities.
        let is_weak = |c: &Communities| c.score < c.shuffled + 0.1;
        let moves = moves(&earlier, &later);
        let from = call(&diff.earlier, &earlier);
        let mut to = call(&diff.later, &later);
        // One that continues keeps its name, whoever is best connected now.
        for (name, continues) in to.iter_mut().zip(&moves.continues) {
            if let Some(old) = continues {
                name.clone_from(&from[*old as usize]);
            }
        }
        Some(Self {
            is_weak: is_weak(&earlier) || is_weak(&later),
            from,
            to,
            moves,
        })
    }

    /// Where a node went, if it moved.
    pub fn about(&self, node: u32) -> Option<String> {
        let m = self.moves.moved.iter().find(|m| m.node == node)?;
        Some(self.describe(m.from, m.to))
    }

    /// From one community to another, in words.
    pub fn describe(&self, from: u32, to: u32) -> String {
        let is_new = self.moves.continues[to as usize].is_none();
        format!(
            "{} → {}{}",
            self.from[from as usize],
            if is_new { "a new one around " } else { "" },
            self.to[to as usize]
        )
    }
}

/// Name each community after its best connected node.
fn call(network: &Network, communities: &Communities) -> Vec<String> {
    let mut best: Vec<Option<u32>> = vec![None; communities.sizes.len()];
    for (&c, node) in communities.of.iter().zip(0u32..) {
        // Nodes in no community are past the end.
        let Some(best) = best.get_mut(c as usize) else {
            continue;
        };
        if best.is_none_or(|b| network.degree(node) > network.degree(b)) {
            *best = Some(node);
        }
    }
    let name = |n: &Option<u32>| n.map_or(String::new(), |n| network.names[n as usize].clone());
    best.iter().map(name).collect()
}
