//! One network at several moments: how it looked in each version.
//!
//! All versions share one set of nodes, so node 7 is the same thing in each.
//! Little changes from one version to the next, so nothing is stored per version.
//! Instead, every node, link and value has the stretch of versions it lasted.

use std::collections::{BTreeSet, HashMap, HashSet};

use crate::words::Words;
use crate::{Column, Graph, Network, Values};

/// One moment of a network.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Version {
    /// What to call it: a file's name, or what a commit says.
    pub name: String,
    /// When it was, in seconds since the start of 1970, if that's known.
    pub time: Option<i64>,
}

/// Versions one after the other, both ends included.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Span {
    /// The first of them.
    pub first: u32,
    /// The last of them.
    pub last: u32,
}

impl Span {
    /// Whether it includes a version.
    pub fn contains(self, version: usize) -> bool {
        (self.first as usize..=self.last as usize).contains(&version)
    }
}

/// A node being there. It can leave and come back, so there can be several.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NodeSpan {
    /// Which node.
    pub node: u32,
    /// How long.
    pub span: Span,
}

/// A link being there with the same strength.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LinkSpan {
    /// Source and target.
    pub ends: [u32; 2],
    /// Its strength.
    pub strength: f32,
    /// How long.
    pub span: Span,
}

/// One known value.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    /// An amount.
    Number(f64),
    /// A moment, in seconds since the start of 1970.
    Time(i64),
    /// Words.
    Text(String),
}

/// A detail of a node staying the same.
#[derive(Clone, Debug, PartialEq)]
pub struct ValueSpan {
    /// Which node.
    pub node: u32,
    /// What it was.
    pub value: Value,
    /// How long.
    pub span: Span,
}

/// A column over all versions. Its values are all of one type.
#[derive(Clone, Debug, PartialEq)]
pub struct ColumnHistory {
    /// What the detail is called.
    pub name: String,
    /// Every value it had.
    pub values: Vec<ValueSpan>,
}

/// How a network changed. [`Recorder`] makes one.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct History {
    /// Its moments, earliest first.
    pub versions: Vec<Version>,
    /// Every node there ever was.
    pub names: Vec<String>,
    /// When each was there.
    pub nodes: Vec<NodeSpan>,
    /// When each link was there.
    pub links: Vec<LinkSpan>,
    /// The nodes' details.
    pub columns: Vec<ColumnHistory>,
}

/// How much is different from the version before.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Change {
    /// Nodes that weren't there.
    pub nodes_added: u32,
    /// Nodes that are gone.
    pub nodes_removed: u32,
    /// Links that weren't there, or have another strength.
    pub links_added: u32,
    /// Links that are gone, or had another strength.
    pub links_removed: u32,
    /// Nodes that stayed, but with other details.
    pub nodes_changed: u32,
}

impl Change {
    /// All of it together.
    pub fn total(self) -> u32 {
        let nodes = self.nodes_added + self.nodes_removed + self.nodes_changed;
        nodes + self.links_added + self.links_removed
    }
}

impl History {
    /// Check that everything refers to nodes and versions that exist, for a
    /// history from a file.
    pub fn check(&self) -> Result<(), String> {
        let (nodes, versions) = (self.names.len(), self.versions.len());
        if versions == 0 {
            return Err("a history needs a version".into());
        }
        let values = || self.columns.iter().flat_map(|c| &c.values);
        let mut spans = (self.nodes.iter().map(|n| (n.node, n.span)))
            .chain(values().map(|v| (v.node, v.span)))
            .chain(self.links.iter().flat_map(|l| l.ends.map(|n| (n, l.span))));
        let is_good = |(node, span): (u32, Span)| {
            (node as usize) < nodes && span.first <= span.last && (span.last as usize) < versions
        };
        if !spans.all(is_good) {
            return Err("the history names a node or version that doesn't exist".into());
        }
        if self
            .links
            .iter()
            .any(|l| !l.strength.is_finite() || l.strength < 0.0)
        {
            return Err("a link's strength must be a number, 0 or more".into());
        }
        // Rust: `discriminant` tells which kind of value it is, whatever's in it.
        let kind = |v: &ValueSpan| std::mem::discriminant(&v.value);
        let is_mixed = |c: &ColumnHistory| c.values.iter().any(|v| kind(v) != kind(&c.values[0]));
        match self.columns.iter().find(|c| is_mixed(c)) {
            Some(c) => Err(format!("{:?} has values of several types", c.name)),
            None => Ok(()),
        }
    }

    /// Which nodes are there in a version.
    pub fn present(&self, version: usize) -> Vec<bool> {
        let mut present = vec![false; self.names.len()];
        for n in self.nodes.iter().filter(|n| n.span.contains(version)) {
            present[n.node as usize] = true;
        }
        present
    }

    /// When a node was there, earliest first.
    pub fn stays(&self, node: u32) -> Vec<Span> {
        let of_node = self.nodes.iter().filter(|n| n.node == node);
        of_node.map(|n| n.span).collect()
    }

    /// The network as it was. It has every node there ever was, but those that
    /// weren't there have no links and no details.
    pub fn at(&self, version: usize) -> Network {
        let links = self.links.iter().filter(|l| l.span.contains(version));
        let (links, strength) = links.map(|l| (l.ends, l.strength)).unzip();
        self.network(links, strength, |span| span.contains(version))
    }

    /// Everything there ever was, at once: each link counts once, and each detail
    /// is the latest known.
    pub fn whole(&self) -> Network {
        let mut place: HashMap<[u32; 2], usize> = HashMap::new();
        let (mut links, mut strength) = (Vec::new(), Vec::<f32>::new());
        for l in &self.links {
            let i = *place.entry(l.ends).or_insert(links.len());
            if i == links.len() {
                links.push(l.ends);
                strength.push(l.strength);
            }
            strength[i] = strength[i].max(l.strength);
        }
        self.network(links, strength, |_| true)
    }

    fn network(
        &self,
        links: Vec<[u32; 2]>,
        strength: Vec<f32>,
        counts: impl Fn(Span) -> bool,
    ) -> Network {
        let nodes = self.names.len();
        let column = |c: &ColumnHistory| {
            // Text is put together first, and made compact when it's complete.
            let mut texts = Vec::new();
            let mut values = match c.values.first().map(|v| &v.value) {
                Some(Value::Number(_)) => Values::Number(vec![None; nodes]),
                Some(Value::Time(_)) => Values::Time(vec![None; nodes]),
                Some(Value::Text(_)) | None => {
                    texts = vec![""; nodes];
                    Values::Text(Words::default())
                }
            };
            // A node's values are in order, so the latest wins.
            for v in c.values.iter().filter(|v| counts(v.span)) {
                let n = v.node as usize;
                match (&mut values, &v.value) {
                    (Values::Number(all), Value::Number(v)) => all[n] = Some(*v),
                    (Values::Time(all), Value::Time(v)) => all[n] = Some(*v),
                    (Values::Text(_), Value::Text(v)) => texts[n] = v,
                    _ => {}
                }
            }
            if let Values::Text(all) = &mut values {
                *all = texts.into_iter().collect();
            }
            Column {
                name: c.name.clone(),
                values,
            }
        };
        Network {
            graph: Graph::new(nodes as u32, links).expect("links are between known nodes"),
            names: self.names.clone(),
            strength,
            columns: self.columns.iter().map(column).collect(),
        }
    }

    /// How much each version changed. Nothing did in the first.
    pub fn changes(&self) -> Vec<Change> {
        let count = self.versions.len();
        let mut changes = vec![Change::default(); count];
        // The version it came in and the one it was gone, if there are such.
        let edges = |span: Span| {
            let (came, went) = (span.first as usize, span.last as usize + 1);
            ((came > 0).then_some(came), (went < count).then_some(went))
        };
        let mut moved: HashSet<(usize, u32)> = HashSet::new();
        for n in &self.nodes {
            let (came, went) = edges(n.span);
            if let Some(i) = came {
                changes[i].nodes_added += 1;
                moved.insert((i, n.node));
            }
            if let Some(i) = went {
                changes[i].nodes_removed += 1;
                moved.insert((i, n.node));
            }
        }
        for l in &self.links {
            let (came, went) = edges(l.span);
            if let Some(i) = came {
                changes[i].links_added += 1;
            }
            if let Some(i) = went {
                changes[i].links_removed += 1;
            }
        }
        // A node counts once, however many of its details changed.
        let mut changed = BTreeSet::new();
        for v in self.columns.iter().flat_map(|c| &c.values) {
            let (came, went) = edges(v.span);
            let both = came.into_iter().chain(went).map(|i| (i, v.node));
            changed.extend(both.filter(|at| !moved.contains(at)));
        }
        for (i, _) in changed {
            changes[i].nodes_changed += 1;
        }
        changes
    }
}

/// Puts a history together from one version after another.
#[derive(Default)]
pub struct Recorder {
    history: History,
    node: HashMap<String, u32>,
    column: HashMap<String, usize>,
    /// Where the latest span of each node, link and value is. Of equal links, the
    /// number tells which it is.
    nodes: HashMap<u32, usize>,
    links: HashMap<([u32; 2], u32), usize>,
    values: HashMap<(usize, u32), usize>,
}

impl Recorder {
    /// Add the next version.
    pub fn add(&mut self, version: Version, network: &Network) {
        let h = &mut self.history;
        let now = h.versions.len() as u32;
        h.versions.push(version);
        let start = Span {
            first: now,
            last: now,
        };
        // Whether something that lasted until then carries on now.
        let carries_on = |span: Span| span.last + 1 == now;

        let mut ids = Vec::with_capacity(network.names.len());
        for name in &network.names {
            let id = *self.node.entry(name.clone()).or_insert_with(|| {
                h.names.push(name.clone());
                h.names.len() as u32 - 1
            });
            ids.push(id);
            match self.nodes.get(&id) {
                Some(&at) if carries_on(h.nodes[at].span) => h.nodes[at].span.last = now,
                _ => {
                    self.nodes.insert(id, h.nodes.len());
                    h.nodes.push(NodeSpan {
                        node: id,
                        span: start,
                    });
                }
            }
        }

        let mut seen: HashMap<[u32; 2], u32> = HashMap::new();
        for (ends, &strength) in network.graph.links().iter().zip(&network.strength) {
            let ends = ends.map(|n| ids[n as usize]);
            let number = seen.entry(ends).or_default();
            let key = (ends, *number);
            *number += 1;
            match self.links.get(&key) {
                Some(&at) if carries_on(h.links[at].span) && h.links[at].strength == strength => {
                    h.links[at].span.last = now;
                }
                _ => {
                    self.links.insert(key, h.links.len());
                    h.links.push(LinkSpan {
                        ends,
                        strength,
                        span: start,
                    });
                }
            }
        }

        for column in &network.columns {
            let c = *self.column.entry(column.name.clone()).or_insert_with(|| {
                h.columns.push(ColumnHistory {
                    name: column.name.clone(),
                    values: Vec::new(),
                });
                h.columns.len() - 1
            });
            let known = h.columns[c].values.first().map(|v| &v.value);
            let is_same = matches!(
                (known, &column.values),
                (None, _)
                    | (Some(Value::Number(_)), Values::Number(_))
                    | (Some(Value::Time(_)), Values::Time(_))
                    | (Some(Value::Text(_)), Values::Text(_))
            );
            if !is_same {
                h.columns[c].become_text();
            }
            let all = &mut h.columns[c].values;
            for (n, &node) in ids.iter().enumerate() {
                let value = match &column.values {
                    _ if !is_same => Some(Value::Text(column.values.show(n as u32))),
                    Values::Number(v) => v[n].map(Value::Number),
                    Values::Time(v) => v[n].map(Value::Time),
                    Values::Text(v) => Some(Value::Text(v[n].to_string())),
                };
                let is_blank = |v: &Value| matches!(v, Value::Text(t) if t.is_empty());
                let Some(value) = value.filter(|v| !is_blank(v)) else {
                    continue;
                };
                match self.values.get(&(c, node)) {
                    Some(&at) if carries_on(all[at].span) && all[at].value == value => {
                        all[at].span.last = now;
                    }
                    _ => {
                        self.values.insert((c, node), all.len());
                        all.push(ValueSpan {
                            node,
                            value,
                            span: start,
                        });
                    }
                }
            }
        }
    }

    /// The history of what was added.
    pub fn finish(self) -> History {
        self.history
    }
}

impl ColumnHistory {
    /// Turn all values into words, because another version has words there.
    fn become_text(&mut self) {
        for v in &mut self.values {
            let text = match &v.value {
                Value::Number(n) => Values::Number(vec![Some(*n)]).show(0),
                Value::Time(t) => Values::Time(vec![Some(*t)]).show(0),
                Value::Text(_) => continue,
            };
            v.value = Value::Text(text);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Pcg32;

    fn version(name: &str) -> Version {
        Version {
            name: name.into(),
            time: None,
        }
    }

    fn network(names: &[&str], links: &[[u32; 2]], sizes: Values) -> Network {
        let names = names.iter().map(|n| n.to_string()).collect::<Vec<_>>();
        let graph = Graph::new(names.len() as u32, links.to_vec()).unwrap();
        let column = Column {
            name: "size".into(),
            values: sizes,
        };
        Network::new(graph, names, vec![1.0; links.len()], vec![column]).unwrap()
    }

    /// `b` leaves and comes back, `c` arrives, and `a` changes size.
    fn example() -> History {
        let mut r = Recorder::default();
        let sizes = |v: &[f64]| Values::Number(v.iter().map(|v| Some(*v)).collect());
        let first = network(&["a", "b"], &[[0, 1]], sizes(&[1.0, 5.0]));
        r.add(version("1"), &first);
        r.add(
            version("2"),
            &network(&["c", "a"], &[[1, 0]], sizes(&[9.0, 2.0])),
        );
        r.add(version("3"), &first);
        r.finish()
    }

    #[test]
    fn tells_what_changed() {
        let h = example();
        h.check().unwrap();
        assert_eq!(h.names, ["a", "b", "c"]);
        assert_eq!(h.present(1), [true, false, true]);
        let span = |first, last| Span { first, last };
        assert_eq!(h.stays(1), [span(0, 0), span(2, 2)]);
        assert_eq!(h.stays(0), [span(0, 2)]);
        let changes = h.changes();
        assert_eq!(changes[0], Change::default());
        let both = Change {
            nodes_added: 1,
            nodes_removed: 1,
            links_added: 1,
            links_removed: 1,
            nodes_changed: 1,
        };
        assert_eq!(changes[1..], [both, both]);
        assert_eq!(both.total(), 5);
    }

    #[test]
    fn the_whole_has_everything_once() {
        let whole = example().whole();
        assert_eq!(whole.graph.links(), [[0, 1], [0, 2]]);
        let latest = Values::Number(vec![Some(1.0), Some(5.0), Some(9.0)]);
        assert_eq!(whole.columns[0].values, latest);
    }

    #[test]
    fn mixed_columns_become_words() {
        let mut r = Recorder::default();
        r.add(
            version("1"),
            &network(&["a"], &[], Values::Number(vec![Some(1.5)])),
        );
        r.add(
            version("2"),
            &network(&["a"], &[], Values::Text(vec!["big"].into())),
        );
        r.add(
            version("3"),
            &network(&["a"], &[], Values::Number(vec![Some(2.0)])),
        );
        let h = r.finish();
        h.check().unwrap();
        let shown = [0, 1, 2].map(|v| h.at(v).columns[0].values.show(0));
        assert_eq!(shown, ["1.5", "big", "2"]);
    }

    #[test]
    fn senseless_histories_are_refused() {
        assert!(History::default().check().is_err());
        let mut h = example();
        h.nodes[0].node = 3;
        assert!(h.check().is_err());
        let mut h = example();
        h.links[0].span.last = 3;
        assert!(h.check().is_err());
        let mut h = example();
        h.columns[0].values[1].value = Value::Time(1);
        assert!(h.check().is_err());
    }

    /// A network in a form that doesn't depend on the order of things: who's
    /// there with which size, and who's linked how strongly.
    fn sorted(n: &Network, present: &[bool]) -> (Vec<String>, Vec<String>) {
        let nodes = (0..n.names.len()).filter(|&i| present[i]);
        let size = |i: usize| n.columns[0].values.show(i as u32);
        let mut nodes: Vec<String> = nodes
            .map(|i| format!("{} {}", n.names[i], size(i)))
            .collect();
        let name = |i: u32| &n.names[i as usize];
        let links = n.graph.links().iter().zip(&n.strength);
        let mut links: Vec<String> = links
            .map(|([a, b], s)| format!("{} {} {s}", name(*a), name(*b)))
            .collect();
        nodes.sort();
        links.sort();
        (nodes, links)
    }

    #[test]
    fn every_version_comes_back_as_it_was() {
        let mut rng = Pcg32::keyed(1, 0, &[]);
        let (mut r, mut added) = (Recorder::default(), Vec::new());
        for v in 0..40 {
            // Any of 12 nodes, in any order, with parallel links and self-links.
            let mut names: Vec<String> = (0..12).map(|i| format!("n{i}")).collect();
            names.retain(|_| rng.below(4) > 0);
            for i in (1..names.len()).rev() {
                names.swap(i, rng.below(i as u32 + 1) as usize);
            }
            let count = names.len() as u32;
            let links: Vec<[u32; 2]> = match count {
                0 => Vec::new(),
                _ => (0..20)
                    .map(|_| [rng.below(count), rng.below(count)])
                    .collect(),
            };
            let strength = links.iter().map(|_| rng.below(2) as f32).collect();
            let sizes = names
                .iter()
                .map(|_| Some(rng.below(3) as f64).filter(|v| *v > 0.0))
                .collect();
            let column = Column {
                name: "size".into(),
                values: Values::Number(sizes),
            };
            let graph = Graph::new(count, links).unwrap();
            let network = Network::new(graph, names, strength, vec![column]).unwrap();
            r.add(version(&v.to_string()), &network);
            added.push(network);
        }
        let h = r.finish();
        h.check().unwrap();
        for (v, network) in added.iter().enumerate() {
            let everyone = vec![true; network.names.len()];
            assert_eq!(
                sorted(&h.at(v), &h.present(v)),
                sorted(network, &everyone),
                "version {v}"
            );
        }
    }
}
