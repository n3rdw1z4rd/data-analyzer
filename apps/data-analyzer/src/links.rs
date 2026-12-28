//! Which links a network has: only those that tools of the node graph make. The file's own
//! are kept apart, for the tool that shows them.

use std::collections::{BTreeMap, HashMap};
use std::ops::Range;
use std::sync::Arc;

use da_analysis::alike::Field;
use da_analysis::filter::{Filter, Step, World};
use da_analysis::linking::{
    Detail, Linked, Linker, Making, Own, Part, Same, link, link_versions, with_links,
};
use da_core::history::LinkSpan;
use da_core::repository::Repository;
use da_core::{History, Network};

use crate::app::older;
use crate::dataset::{Dataset, Looks};
use crate::pins::{Pins, Spot};
use crate::versions::Versions;

/// The only sign in a project of tools that make links, which older ones don't have.
pub const HAS_LINKS: &str = "node graph has links";
/// The same for tools that read a history.
pub const HAS_HISTORY: &str = "node graph has history";
/// How far apart times may be, in seconds, and what to call that.
pub const GAPS: [(f64, &str); 9] = [
    (0.0, "the same moment"),
    (60.0, "1 minute"),
    (600.0, "10 minutes"),
    (3_600.0, "1 hour"),
    (21_600.0, "6 hours"),
    (86_400.0, "1 day"),
    (604_800.0, "1 week"),
    (2_592_000.0, "30 days"),
    (31_536_000.0, "1 year"),
];

/// Everything it takes to make links, away from the UI thread.
pub struct Wanted {
    network: Arc<Network>,
    own: Arc<Own>,
    fields: Vec<Field>,
    versions: Option<WantedVersions>,
    makings: Vec<Making>,
}

/// The same for a network with versions.
struct WantedVersions {
    history: Arc<History>,
    own: Arc<Vec<LinkSpan>>,
    repository: Option<Arc<Repository>>,
}

/// Links ready to be shown.
pub struct Made {
    /// The network they're for, to notice if it's another by now.
    network: Arc<Network>,
    history: Option<Arc<History>>,
    parts: Vec<Part>,
    new: New,
}

/// What's different.
enum New {
    /// The links are the same as before.
    Nothing,
    // Rust: boxed, because one variant shouldn't make all of them large.
    Network(Box<(Network, Looks)>),
    History(Box<History>),
}

impl Wanted {
    /// Make the links. Slow for many nodes.
    pub fn make(self) -> Made {
        let network = self.network;
        if let Some(v) = self.versions {
            let repository = v.repository.as_deref();
            let linked = link_versions(
                &v.history.names,
                &v.own,
                self.own.undirected,
                repository,
                &self.makings,
            );
            let new = if linked.links == v.history.links {
                New::Nothing
            } else {
                New::History(Box::new(History {
                    links: linked.links,
                    ..(*v.history).clone()
                }))
            };
            return Made {
                network,
                history: Some(v.history),
                parts: linked.parts,
                new,
            };
        }
        let Linked { links, parts } = link(&network, &self.own, &self.fields, &self.makings);
        let before = network.graph.links().iter().zip(&network.strength);
        let is_same = links.len() == network.graph.links().len()
            && before.zip(&links).all(|((a, s), (b, t))| (a, s) == (b, t));
        let new = if is_same {
            New::Nothing
        } else {
            let linked = with_links(&network, links);
            let looks = Looks::new(&linked);
            New::Network(Box::new((linked, looks)))
        };
        Made {
            network,
            history: None,
            parts,
            new,
        }
    }
}

impl Dataset {
    /// Say that links of the file go from one end to the other, or don't.
    pub(super) fn set_undirected(&mut self, undirected: bool) {
        Arc::make_mut(&mut self.own).undirected = undirected;
    }

    /// How many links have a direction. They come before the others.
    pub fn directed_links(&self) -> usize {
        let undirected = self.own.undirected;
        let parts = self.parts.iter();
        let directed = parts.filter(|p| p.making.linker.has_direction(undirected));
        directed.map(|p| p.links.len()).sum()
    }

    /// Whether every link goes from one end to the other, rather than just between them.
    pub fn has_direction(&self) -> bool {
        self.directed_links() == self.network.graph.links().len()
    }

    /// What it takes to make these links instead of those there are.
    pub fn want_links(&self, makings: Vec<Making>) -> Wanted {
        Wanted {
            network: self.network.clone(),
            own: self.own.clone(),
            fields: self.fields.clone(),
            versions: self.versions.as_ref().map(|v| WantedVersions {
                history: v.history.clone(),
                own: self.own_versions.clone(),
                repository: self.files.as_ref().map(|f| f.repository.clone()),
            }),
            makings,
        }
    }

    /// Whether these are the links that are shown.
    pub fn is_linked_by(&self, makings: &[Making]) -> bool {
        // Those with a direction come first, whichever order the tools are in.
        let is_there = |m: &Making| self.parts.iter().any(|p| p.making == *m);
        self.parts.len() == makings.len() && makings.iter().all(is_there)
    }

    /// Show links that were made. Returns whether they're others than before, or `None` if
    /// they were made for something else that was shown.
    pub fn take_links(&mut self, made: Made) -> Option<bool> {
        let fits = match (&made.history, &self.versions) {
            (Some(for_history), Some(v)) => Arc::ptr_eq(for_history, &v.history),
            (None, None) => Arc::ptr_eq(&made.network, &self.network),
            _ => false,
        };
        if !fits {
            return None;
        }
        let count = self.directed_links();
        let directed = self.network.graph.links()[..count].to_vec();
        match made.new {
            New::Nothing => {
                self.set_parts(made.parts);
                return Some(false);
            }
            New::Network(new) => {
                let (network, looks) = *new;
                self.relink(network, looks);
                self.set_parts(made.parts);
            }
            New::History(history) => {
                let Some(versions) = &mut self.versions else {
                    return None;
                };
                let base = versions.compared.as_ref().map(|c| c.base);
                let mut changed = Versions::new(*history);
                (changed.now, changed.duration) = (versions.now, versions.duration);
                *versions = changed;
                self.set_parts(made.parts);
                self.show_version(base);
            }
        }
        let count = self.directed_links();
        if let Some(layering) = &mut self.layering
            && self.network.graph.links()[..count] != directed[..]
        {
            layering.outdated = true;
        }
        Some(true)
    }

    /// Say which links are from which tool. With versions, that's about all of them.
    pub(super) fn set_parts(&mut self, parts: Vec<Part>) {
        self.part_spans = match self.versions {
            Some(_) => parts.iter().map(|p| p.links.clone()).collect(),
            None => Vec::new(),
        };
        self.parts = parts;
        self.count_parts();
    }

    /// Find out which links each tool has in the version being looked at.
    pub(super) fn count_parts(&mut self) {
        let Some(v) = &self.versions else { return };
        let mut at = 0;
        for (part, spans) in self.parts.iter_mut().zip(&self.part_spans) {
            let spans = &v.history.links[spans.clone()];
            let count = spans.iter().filter(|l| l.span.contains(v.now)).count();
            part.links = at..at + count;
            at += count;
        }
    }

    /// The network and its history as they're saved: with the file's own links, whatever
    /// tools make of them. Copying takes a moment, so that's for another thread.
    pub fn as_saved(
        &self,
    ) -> impl FnOnce() -> (Arc<Network>, Option<Arc<History>>) + Send + 'static {
        let (network, own) = (self.network.clone(), self.own.clone());
        let versions = self.versions.as_ref().map(|v| (v.history.clone(), v.now));
        let own_versions = self.own_versions.clone();
        let repository = self.files.as_ref().map(|f| f.repository.clone());
        move || {
            let Some((history, now)) = versions else {
                if network.graph.links() == own.links && network.strength == own.strength {
                    return (network, None);
                }
                let links = own.links.iter().copied().zip(own.strength.iter().copied());
                return (Arc::new(with_links(&network, links.collect())), None);
            };
            let own = repository
                .as_ref()
                .map_or(&own_versions[..], |r| &r.imports);
            if history.links == own {
                return (network, Some(history));
            }
            let links = own.iter().filter(|l| l.span.contains(now));
            let links = links.map(|l| (l.ends, l.strength)).collect();
            let history = History {
                links: own.to_vec(),
                ..(*history).clone()
            };
            (
                Arc::new(with_links(&network, links)),
                Some(Arc::new(history)),
            )
        }
    }

    /// Make the links that the tools in `view` ask for. Older projects, and files that
    /// were just opened, get tools for the links they have.
    pub(super) fn link_by_tools(&mut self) {
        if !self.view.contains_key(HAS_LINKS) {
            self.add_linkers();
        }
        if !self.view.contains_key(HAS_HISTORY) {
            self.add_history();
        }
        let filter = self.view.get("node graph").and_then(|t| older::read(t));
        let filter = filter.filter(|f| f.check().is_ok()).unwrap_or_default();
        let network = self.network_for_places();
        let (selected, pinned) = (chosen_in(&self.view, &network), self.pinned_in_view());
        let makings = filter.makings(
            &World {
                network: &network,
                absent: &vec![false; network.names.len()],
                selected: &selected,
                pinned: &pinned,
                directed: 0,
                reversed: false,
                answers: &HashMap::new(),
            },
            |_| false,
        );
        let makings: Vec<Making> = makings.into_iter().filter_map(|(_, m)| m.ok()).collect();
        if !self.is_linked_by(&makings) {
            let made = self.want_links(makings).make();
            self.take_links(made);
        }
    }

    /// Put tools for the links that are there into `view`.
    fn add_linkers(&mut self) {
        // Nobody has looked at it yet.
        let is_new = self.view.is_empty();
        // Older projects kept links from a rule after those from the file.
        let first = self.view.remove("rule links from");
        let first = first.and_then(|n| n.parse::<usize>().ok());
        let first = first.filter(|&n| n < self.own.links.len());
        let rule = self.view.remove("rule").filter(|_| first.is_some());
        if let Some(first) = first {
            let own = Arc::make_mut(&mut self.own);
            own.links.truncate(first);
            own.strength.truncate(first);
        }
        let columns = self.network.columns.iter().map(|c| c.name.as_str());
        let columns: Vec<&str> = columns.collect();
        let same = rule.map(|rule| {
            let known = read_rule(&rule, &columns);
            known.unwrap_or_else(|| checked(&self.view))
        });
        let wires = self.view.remove("wires");
        let has_own = !self.own.links.is_empty() || !self.own_versions.is_empty();
        let own = match (&self.files, wires.as_deref()) {
            (Some(files), _) if is_new => files.linkers(&self.network.names),
            (Some(_), Some("together")) => vec![Linker::Together],
            (Some(_), _) => vec![Linker::Imports],
            _ => has_own.then_some(Linker::File).into_iter().collect(),
        };
        self.view.insert(HAS_LINKS.into(), "true".into());
        if !own.is_empty() || same.is_some() {
            self.edit_tools(|filter| add_to(filter, own, same));
        }
    }

    /// Put a tool for the history that was read into `view`, which nobody asked for in older
    /// projects.
    fn add_history(&mut self) {
        self.view.insert(HAS_HISTORY.into(), "true".into());
        let system = self.files.as_ref().and_then(|f| f.system());
        if let Some(system) = system.map(String::from) {
            self.edit_tools(|filter| filter.insert_first(Step::History(system)));
        }
    }

    /// Change the tools in `view`, or the usual ones if it has none.
    fn edit_tools(&mut self, edit: impl FnOnce(&mut Filter)) {
        let filter = self.view.get("node graph").and_then(|t| older::read(t));
        let filter = filter.filter(|f| f.check().is_ok());
        let is_new = filter.is_none();
        let mut filter = filter.unwrap_or_else(Filter::usual);
        edit(&mut filter);
        if let Ok(text) = toml::to_string(&filter) {
            self.view.insert("node graph".into(), text);
        }
        if is_new {
            let by_hand = "node graph by hand".to_string();
            self.view.insert(by_hand, "false".into());
        }
    }

    /// The nodes that are pinned in `view`, in order.
    fn pinned_in_view(&self) -> Vec<u32> {
        let pins = Pins::restore(&self.network, self.folders(), &self.view);
        let nodes = pins.list().iter().flat_map(|p| match p.spot {
            Spot::Node(n) => vec![n],
            Spot::Link(_) => Vec::new(),
            Spot::Folder(f) => self.files.as_ref().map_or(Vec::new(), |files| {
                files.container(f, &self.absent, &[]).files
            }),
        });
        let mut nodes: Vec<u32> = nodes.collect();
        nodes.sort_unstable();
        nodes.dedup();
        nodes
    }
}

/// Add tools for a file's own links, in this order, and for those that a rule made.
fn add_to(filter: &mut Filter, own: Vec<Linker>, same: Option<Same>) {
    if let Some(same) = same {
        // The tool that made them, if it's still there.
        let linker = filter.tools.iter_mut().find_map(|b| match &mut b.step {
            Step::Link(Linker::Same(old)) => Some(old),
            _ => None,
        });
        match linker {
            Some(old) => *old = same,
            None => filter.insert_first(Step::Link(Linker::Same(same))),
        }
    }
    // Each goes right after the start, so the first one goes in last.
    for own in own.into_iter().rev() {
        filter.insert_first(Step::Link(own));
    }
}

/// The nodes that are selected in a project.
fn chosen_in(view: &BTreeMap<String, String>, network: &Network) -> Vec<u32> {
    if let Some(all) = view.get("selected nodes") {
        let nodes = all.split(' ').filter_map(|n| n.parse().ok());
        return nodes.filter(|&n| n < network.graph.node_count()).collect();
    }
    let name = view.get("selected");
    let place = name.and_then(|name| network.names.iter().position(|n| n == name));
    place.map(|n| n as u32).into_iter().collect()
}

/// What a rule went by, given what older projects say about it, such as "kind or place
/// within 5 km". `None` if there's no telling.
fn read_rule(text: &str, columns: &[&str]) -> Option<Same> {
    let all = text.contains(" and ");
    let word = if all { " and " } else { " or " };
    let details = text.split(word).map(|text| {
        let (name, within) = match text.rsplit_once(" within ") {
            // The name may have that in it itself.
            Some((name, within)) if !columns.contains(&text) => (name, read_gap(within)?),
            _ => (text, 0.0),
        };
        let column = columns.contains(&name).then(|| name.to_string());
        (column.is_some() || name == "place").then_some(Detail { column, within })
    });
    // Rust: collecting `Option`s gives `None` if any of them is.
    let details = details.collect::<Option<_>>()?;
    Some(Same { details, all })
}

/// How near, such as "5", "5 km" or "10 minutes".
fn read_gap(text: &str) -> Option<f64> {
    if let Some((seconds, _)) = GAPS.iter().find(|(_, name)| *name == text) {
        return Some(*seconds);
    }
    let number = text.trim_end_matches(" km").trim_end_matches(" seconds");
    number.parse().ok()
}

/// The details that are checked in a project.
fn checked(view: &BTreeMap<String, String>) -> Same {
    let lines = (0..).map_while(|i| view.get(&format!("match {i}")));
    let detail = |text: &String| {
        let parts: Vec<&str> = text.splitn(3, '|').collect();
        let [kind, within, name] = parts[..] else {
            return None;
        };
        Some(Detail {
            column: (kind == "column").then(|| name.to_string()),
            within: within.parse().ok()?,
        })
    };
    Same {
        details: lines.filter_map(detail).collect(),
        all: view.get("match all").is_some_and(|v| v == "true"),
    }
}

/// Where the links of a new part are, before there are versions.
pub fn own_part(links: Range<usize>) -> Part {
    Part {
        making: Making::everyone(Linker::File),
        links,
        skipped: 0,
        lost: 0,
        problem: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_rules_of_older_projects() {
        let columns = ["kind", "size within reach", "seen"];
        let read = |text| read_rule(text, &columns);
        let detail = |column: Option<&str>, within| Detail {
            column: column.map(String::from),
            within,
        };
        assert_eq!(
            read("kind or place within 5 km"),
            Some(Same {
                details: vec![detail(Some("kind"), 0.0), detail(None, 5.0)],
                all: false,
            })
        );
        let same = read("seen within 10 minutes and size within reach").unwrap();
        assert!(same.all);
        assert_eq!(same.details[0], detail(Some("seen"), 600.0));
        assert_eq!(same.details[1].column.as_deref(), Some("size within reach"));
        assert_eq!(read("gone"), None);
        assert_eq!(read("kind within reason"), None);
    }
}
