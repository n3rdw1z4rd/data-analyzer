//! Makes the links that tools of the node graph ask for. No network has links but those,
//! so there's always a tool that says where a link is from.

use std::collections::{HashMap, HashSet};
use std::ops::Range;

use da_core::history::LinkSpan;
use da_core::repository::Repository;
use da_core::{Graph, Network, Values, language};
use serde::{Deserialize, Serialize};

use crate::alike::{Field, Source, Unit};
use crate::rule::{MOST_LINKS, TooMany, link_everyone};

/// What makes links.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Linker {
    /// The links that are in the file.
    File,
    /// A detail says which other row this one belongs to.
    PointsTo(PointsTo),
    /// Nodes with similar details.
    Same(Same),
    /// A file imports, includes or uses another, whatever language it's in.
    Imports,
    /// The same, only for files in this language: one of [`language::NAMES`].
    Code(String),
    /// The same commits changed both files.
    Together,
}

/// How rows say which other row they belong to, such as by a `parent_id`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PointsTo {
    /// The column that points. Empty if none was chosen yet.
    pub from: String,
    /// The column with what it points to. Empty for the nodes' names.
    pub to: String,
}

/// What nodes need to have in common.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Same {
    /// The details to compare.
    pub details: Vec<Detail>,
    /// They all have to match, instead of any.
    pub all: bool,
}

/// A detail to compare.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Detail {
    /// The column. `None` for the place on Earth, which takes two.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub column: Option<String>,
    /// How far apart two values may be and still match, as in [`Field::within`].
    pub within: f64,
}

/// Links to make between some nodes. If it's equal to another, so are the links.
#[derive(Clone, Debug, PartialEq)]
pub struct Making {
    /// What makes them.
    pub linker: Linker,
    /// Whether each node can get links. `None` if all can.
    pub within: Option<Vec<bool>>,
    /// Whether every column that it needs is there.
    pub is_complete: bool,
}

/// The two ends of a link, and its strength.
pub type Link = ([u32; 2], f32);

/// The links from one tool.
#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    /// What was asked for.
    pub making: Making,
    /// Where they are among all links.
    pub links: Range<usize>,
    /// How many weren't made, because a tool before had linked the same two.
    pub skipped: usize,
    /// Rows that point to something that isn't there.
    pub lost: usize,
    /// Why it made none.
    pub problem: Option<String>,
}

/// Links from several tools, those with a direction first.
#[derive(Clone, Debug, PartialEq)]
pub struct Linked<L> {
    /// The links.
    pub links: Vec<L>,
    /// Which are from which tool.
    pub parts: Vec<Part>,
}

/// The links that a file came with.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Own {
    /// Source and target of each.
    pub links: Vec<[u32; 2]>,
    /// How strong each is.
    pub strength: Vec<f32>,
    /// They're just between nodes, and don't go from one to the other.
    pub undirected: bool,
}

// Rust: `derive` would ask for a default link as well, which there's no use for.
impl<L> Default for Linked<L> {
    fn default() -> Self {
        Self {
            links: Vec::new(),
            parts: Vec::new(),
        }
    }
}

impl Linker {
    /// Whether its links go from one node to the other, rather than just between them.
    /// `undirected` says that the file's don't.
    pub fn has_direction(&self, undirected: bool) -> bool {
        match self {
            Self::File => !undirected,
            Self::PointsTo(_) | Self::Imports | Self::Code(_) => true,
            Self::Same(_) | Self::Together => false,
        }
    }

    /// The columns it goes by.
    pub fn columns(&self) -> impl Iterator<Item = &str> {
        let (points, same) = match self {
            Self::PointsTo(p) => (vec![&p.from, &p.to], None),
            Self::Same(same) => (Vec::new(), Some(same)),
            _ => (Vec::new(), None),
        };
        let details = same.into_iter().flat_map(|s| &s.details);
        let all = points
            .into_iter()
            .chain(details.filter_map(|d| d.column.as_ref()));
        all.map(String::as_str).filter(|name| !name.is_empty())
    }
}

impl Making {
    /// Links between all nodes.
    pub fn everyone(linker: Linker) -> Self {
        Self {
            linker,
            within: None,
            is_complete: true,
        }
    }

    fn allows(&self, ends: [u32; 2]) -> bool {
        let within = self.within.as_ref();
        within.is_none_or(|w| ends.iter().all(|&n| w[n as usize]))
    }
}

/// In the order their links go: those with a direction first.
fn in_order(makings: &[Making], undirected: bool) -> Vec<&Making> {
    let (with, without): (Vec<&Making>, Vec<&Making>) = makings
        .iter()
        .partition(|m| m.linker.has_direction(undirected));
    [with, without].concat()
}

/// A part without links so far.
fn part(making: &Making, at: usize) -> Part {
    Part {
        making: making.clone(),
        links: at..at,
        skipped: 0,
        lost: 0,
        problem: None,
    }
}

/// Make links between a network's nodes. It doesn't matter which it has already. `fields`
/// are the details that nodes can have in common.
pub fn link(network: &Network, own: &Own, fields: &[Field], makings: &[Making]) -> Linked<Link> {
    let mut all = Linked::default();
    let mut known: HashSet<[u32; 2]> = HashSet::new();
    for making in in_order(makings, own.undirected) {
        let mut part = part(making, all.links.len());
        let mut add = |links: &mut Vec<Link>, ends: [u32; 2], strength| {
            // A file can say something twice, but two tools shouldn't.
            if known.contains(&ends) {
                part.skipped += 1;
            } else {
                links.push((ends, strength));
            }
        };
        match &making.linker {
            Linker::File => {
                let links = own.links.iter().zip(&own.strength);
                for (&ends, &strength) in links.filter(|(ends, _)| making.allows(**ends)) {
                    add(&mut all.links, ends, strength);
                }
            }
            Linker::PointsTo(points) => match pointers(network, points, making) {
                Ok((links, lost)) => {
                    let links = links.into_iter();
                    links.for_each(|ends| add(&mut all.links, ends, 1.0));
                    part.lost = lost;
                }
                Err(why) => part.problem = Some(why),
            },
            Linker::Same(same) => match similar(network, fields, same, making, &all.links) {
                Ok((links, skipped)) => {
                    all.links.extend(links);
                    part.skipped = skipped;
                }
                Err(why) => part.problem = Some(why),
            },
            Linker::Imports | Linker::Code(_) | Linker::Together => {
                part.problem = Some("Only for a repository or folder".into());
            }
        }
        part.links.end = all.links.len();
        known.extend(all.links[part.links.clone()].iter().map(|l| l.0));
        all.parts.push(part);
    }
    all
}

/// The same for a network with versions, whose links come and go. `names` are its nodes'.
pub fn link_versions(
    names: &[String],
    own: &[LinkSpan],
    undirected: bool,
    repository: Option<&Repository>,
    makings: &[Making],
) -> Linked<LinkSpan> {
    let mut all = Linked::<LinkSpan>::default();
    // Where the parts with imports are, which can have the same ones.
    let mut imported: Vec<Range<usize>> = Vec::new();
    for making in in_order(makings, undirected) {
        let mut part = part(making, all.links.len());
        let found = match (&making.linker, repository) {
            (Linker::File, None) => Ok(own),
            (Linker::Imports | Linker::Code(_), Some(r)) => Ok(&r.imports[..]),
            (Linker::Together, Some(r)) => Ok(&r.together[..]),
            (Linker::Imports | Linker::Code(_) | Linker::Together, None) => {
                Err("Only for a repository or folder")
            }
            (Linker::File, Some(_)) => Err("Files are linked by other tools"),
            _ => Err("Not in a network with versions"),
        };
        match found {
            Ok(links) => {
                // Whichever file imports the other decides.
                let is_in = |l: &&LinkSpan| match &making.linker {
                    Linker::Code(name) => language::name_of(&names[l.ends[0] as usize])
                        .is_some_and(|found| found == name),
                    _ => true,
                };
                let is_import = matches!(making.linker, Linker::Imports | Linker::Code(_));
                let before = imported.iter().filter(|_| is_import);
                let before = before.flat_map(|part| &all.links[part.clone()]);
                let known: HashSet<_> = before.map(|l| (l.ends, l.span.first)).collect();
                let links = links.iter().filter(|l| making.allows(l.ends)).filter(is_in);
                let (new, old): (Vec<&LinkSpan>, Vec<&LinkSpan>) =
                    links.partition(|l| !known.contains(&(l.ends, l.span.first)));
                part.skipped = old.len();
                if is_import {
                    imported.push(all.links.len()..all.links.len() + new.len());
                }
                all.links.extend(new);
            }
            Err(why) => part.problem = Some(why.into()),
        }
        part.links.end = all.links.len();
        all.parts.push(part);
    }
    all
}

/// The network with these links instead of its own.
pub fn with_links(network: &Network, links: Vec<Link>) -> Network {
    let (links, strength) = links.into_iter().unzip();
    let count = network.graph.node_count();
    Network {
        graph: Graph::new(count, links).expect("links are between known nodes"),
        names: network.names.clone(),
        strength,
        columns: network.columns.clone(),
    }
}

/// Links from each row to those it points to, and how many point to nothing.
fn pointers(
    network: &Network,
    points: &PointsTo,
    making: &Making,
) -> Result<(Vec<[u32; 2]>, usize), String> {
    if points.from.is_empty() {
        return Err("Choose the column that points".into());
    }
    let column = |name: &str| {
        let column = network.columns.iter().find(|c| c.name == name);
        column
            .map(|c| &c.values)
            .ok_or_else(|| format!("There's no detail called {name}"))
    };
    let from = column(&points.from)?;
    let to = match points.to.as_str() {
        "" => None,
        name => Some(column(name)?),
    };
    let count = network.names.len() as u32;
    let is_in = |n: u32| making.allows([n, n]);
    let mut places: HashMap<String, Vec<u32>> = HashMap::new();
    for n in 0..count {
        let name = match to {
            None => network.names[n as usize].clone(),
            Some(values) => values.show(n),
        };
        if !name.is_empty() {
            places.entry(name).or_default().push(n);
        }
    }
    let (mut links, mut lost) = (Vec::new(), 0);
    for n in (0..count).filter(|&n| is_in(n)) {
        let target = from.show(n);
        if target.is_empty() {
            continue;
        }
        let Some(others) = places.get(&target) else {
            lost += 1;
            continue;
        };
        // A row that points to itself has nothing to be linked to.
        let others = others.iter().filter(|&&other| other != n && is_in(other));
        links.extend(others.map(|&other| [n, other]));
        if links.len() > MOST_LINKS {
            let what = if points.to.is_empty() {
                "Names"
            } else {
                &points.to
            };
            return Err(format!(
                "Too many links: {what} has the same value too often"
            ));
        }
    }
    Ok((links, lost))
}

/// Links between nodes with similar details, and how many pairs had one already.
fn similar(
    network: &Network,
    fields: &[Field],
    same: &Same,
    making: &Making,
    already: &[Link],
) -> Result<(Vec<Link>, usize), String> {
    if same.details.is_empty() {
        return Err("Choose what linked nodes should share".into());
    }
    let mut wanted = Vec::new();
    for detail in &same.details {
        let is_it = |f: &&Field| match (f.source, &detail.column) {
            (Source::Column(column), Some(name)) => network.columns[column].name == *name,
            (Source::Place { .. }, None) => true,
            _ => false,
        };
        let Some(field) = fields.iter().find(is_it) else {
            let name = detail.column.as_deref().unwrap_or("place");
            return Err(format!("There's no {name} to compare"));
        };
        let within = match field.unit {
            Unit::Words => field.within,
            _ if detail.within.is_finite() && detail.within >= 0.0 => detail.within,
            _ => 0.0,
        };
        wanted.push(Field { within, ..*field });
    }
    let mut part = with_links(network, already.to_vec());
    if let Some(nodes) = &making.within {
        // Nodes without details match nobody.
        let columns = part.columns.iter_mut();
        columns.for_each(|c: &mut da_core::Column| c.values.keep(nodes));
    }
    let made = link_everyone(&part, already.len(), &wanted, same.all).map_err(refusal)?;
    let links = made.network.graph.links()[already.len()..].iter().copied();
    let strength = made.network.strength[already.len()..].iter().copied();
    Ok((links.zip(strength).collect(), made.skipped))
}

/// Why there are no links, and what to do about it.
fn refusal(why: TooMany) -> String {
    let millions = MOST_LINKS / 1_000_000;
    let why = match why {
        TooMany::Links(_) | TooMany::MoreLinks => {
            format!("More than {millions} million links.")
        }
        TooMany::Checks => "Too many pairs of nodes to compare.".into(),
    };
    format!("{why} Take something rarer, a smaller distance, or match on all.")
}

/// Whether a column has values that could point to rows.
pub fn can_point(values: &Values) -> bool {
    !matches!(values, Values::Time(_))
}

#[cfg(test)]
mod tests {
    use da_core::Column;

    use super::*;

    /// Four people: two work for the first, who works for somebody unknown.
    fn people() -> Network {
        let text = |name: &str, values: [&str; 4]| Column {
            name: name.into(),
            values: Values::Text(values.to_vec().into()),
        };
        Network {
            graph: Graph::new(4, vec![]).unwrap(),
            names: ["a", "b", "c", "d"].map(String::from).to_vec(),
            strength: vec![],
            columns: vec![
                text("boss", ["z", "a", "a", ""]),
                text("town", ["x", "x", "y", "x"]),
                Column {
                    name: "id".into(),
                    values: Values::Number([1.0, 2.0, 3.0, 4.0].map(Some).to_vec()),
                },
                Column {
                    name: "parent".into(),
                    values: Values::Number(vec![None, Some(1.0), Some(2.0), Some(4.0)]),
                },
            ],
        }
    }

    fn town() -> Linker {
        Linker::Same(Same {
            details: vec![Detail {
                column: Some("town".into()),
                within: 0.0,
            }],
            all: false,
        })
    }

    fn points(from: &str, to: &str) -> Linker {
        let (from, to) = (from.into(), to.into());
        Linker::PointsTo(PointsTo { from, to })
    }

    fn run(own: &Own, makings: &[Making]) -> Linked<Link> {
        let network = people();
        let fields = crate::alike::fields(&network, &network.summaries());
        link(&network, own, &fields, makings)
    }

    fn ends(linked: &Linked<Link>) -> Vec<[u32; 2]> {
        linked.links.iter().map(|l| l.0).collect()
    }

    #[test]
    fn rows_point_to_names_or_another_column() {
        let own = Own::default();
        let made = run(&own, &[Making::everyone(points("boss", ""))]);
        assert_eq!(ends(&made), [[1, 0], [2, 0]]);
        assert_eq!(made.parts[0].lost, 1, "nobody is called z");
        // The last one points to itself.
        let made = run(&own, &[Making::everyone(points("parent", "id"))]);
        assert_eq!(ends(&made), [[1, 0], [2, 1]]);
        assert_eq!(made.parts[0].lost, 0);
        for (from, to) in [("", ""), ("boss", "nothing"), ("nothing", "")] {
            let made = run(&own, &[Making::everyone(points(from, to))]);
            assert!(made.links.is_empty() && made.parts[0].problem.is_some());
        }
    }

    #[test]
    fn tools_work_side_by_side() {
        let own = Own {
            links: vec![[1, 0], [3, 2]],
            strength: vec![2.0, 5.0],
            undirected: false,
        };
        let makings = [
            Making::everyone(town()),
            Making::everyone(points("boss", "")),
            Making::everyone(Linker::File),
        ];
        let made = run(&own, &makings);
        // Those with a direction first, and no two tools link the same two.
        assert_eq!(ends(&made), [[1, 0], [2, 0], [3, 2], [0, 3], [1, 3]]);
        let parts: Vec<_> = made
            .parts
            .iter()
            .map(|p| (p.links.clone(), p.skipped))
            .collect();
        assert_eq!(parts, [(0..2, 0), (2..3, 1), (3..5, 1)]);
        assert_eq!(made.links[2].1, 5.0);
        // Without a direction, the file's go with the rest.
        let own = Own {
            undirected: true,
            ..own
        };
        let made = run(&own, &makings);
        assert_eq!(made.parts[0].making.linker, points("boss", ""));
        assert!(run(&own, &[]).links.is_empty());
    }

    #[test]
    fn links_only_nodes_that_are_wired_in() {
        let own = Own {
            links: vec![[0, 1], [0, 3]],
            strength: vec![1.0, 1.0],
            undirected: false,
        };
        let within = Some(vec![true, false, true, true]);
        let some = |linker| Making {
            within: within.clone(),
            ..Making::everyone(linker)
        };
        assert_eq!(ends(&run(&own, &[some(Linker::File)])), [[0, 3]]);
        assert_eq!(ends(&run(&own, &[some(town())])), [[0, 3]]);
        let made = run(&own, &[some(points("boss", ""))]);
        assert_eq!(ends(&made), [[2, 0]]);
    }

    #[test]
    fn says_what_is_missing() {
        let nothing = Making::everyone(Linker::Same(Same::default()));
        let problem = |making| run(&Own::default(), &[making]).parts[0].problem.clone();
        assert!(problem(nothing).unwrap().contains("Choose"));
        assert!(problem(Making::everyone(Linker::Imports)).is_some());
        assert!(refusal(TooMany::Links(2_000_000)).contains("1 million links"));
        assert!(refusal(TooMany::Checks).contains("something rarer"));
    }

    #[test]
    fn versions_have_links_of_several_kinds() {
        let span = |a, b| LinkSpan {
            ends: [a, b],
            strength: 1.0,
            span: da_core::history::Span { first: 0, last: 1 },
        };
        let repository = Repository {
            imports: vec![span(0, 1), span(1, 2)],
            together: vec![span(0, 2)],
            ..Repository::default()
        };
        let makings = [Linker::Together, Linker::Imports].map(Making::everyone);
        let names = ["a.rs", "b.ts", "c.rs"].map(String::from);
        let made = link_versions(&names, &[], false, Some(&repository), &makings);
        let ends: Vec<_> = made.links.iter().map(|l| l.ends).collect();
        assert_eq!(ends, [[0, 1], [1, 2], [0, 2]]);
        assert_eq!(made.parts[1].links, 2..3);
        // One language at a time. What two tools have in common is there once.
        let makings = [
            Linker::Code("Rust".into()),
            Linker::Imports,
            Linker::Code("TypeScript".into()),
        ];
        let makings = makings.map(Making::everyone);
        let made = link_versions(&names, &[], false, Some(&repository), &makings);
        let ends: Vec<_> = made.links.iter().map(|l| l.ends).collect();
        assert_eq!(ends, [[0, 1], [1, 2]]);
        let parts = made.parts.iter().map(|p| (p.links.len(), p.skipped));
        assert_eq!(parts.collect::<Vec<_>>(), [(1, 0), (1, 1), (0, 1)]);
        let made = link_versions(&names, &[span(0, 1)], false, None, &makings);
        assert!(made.links.is_empty() && made.parts[0].problem.is_some());
        let made = link_versions(
            &names,
            &[span(0, 1)],
            true,
            None,
            &[Making::everyone(town())],
        );
        assert!(made.links.is_empty() && made.parts[0].problem.is_some());
    }
}
