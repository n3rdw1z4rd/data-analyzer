//! Puts a network together from a file that lists nodes and links, in any order.
//! What such files have in common is here; each kind has its own reader.

use std::collections::{HashMap, HashSet};

use da_core::{Column, Graph, Network};

use crate::rows_csv::{is_missing, recognize};
use crate::{Import, Problems};

/// Longest name for a node, in characters.
const MAX_NAME: usize = 80;
/// Longer ones are almost certainly a misread file.
const MAX_ID: usize = 1_000;
/// Details that name a node, best first.
const NAMES: [&str; 3] = ["label", "name", "title"];
/// Details that say how strong a link is.
const STRENGTH: [&str; 3] = ["weight", "strength", "value"];

/// Whether a link's detail is its strength, going by what it's called.
pub(crate) fn is_strength(name: &str) -> bool {
    STRENGTH.iter().any(|s| name.eq_ignore_ascii_case(s))
}

/// A link as the file has it.
#[derive(Clone, Debug, Default)]
pub(crate) struct Link {
    /// The ids of the nodes at both ends. Empty if the file doesn't say.
    pub ends: [String; 2],
    /// How strong it is, if the file says.
    pub strength: Option<String>,
    /// Whether it goes from the first to the second, rather than just between them.
    pub is_directed: bool,
}

/// One detail of the nodes, while it's being read.
struct Details {
    name: String,
    /// As many as there were nodes when the last value came.
    cells: Vec<String>,
    /// For nodes that don't say.
    default: String,
}

/// A network that isn't finished.
#[derive(Default)]
pub(crate) struct Builder {
    ids: Vec<String>,
    by_id: HashMap<String, u32>,
    labels: Vec<String>,
    columns: Vec<Details>,
    /// Where each column is, by what the file calls it itself.
    by_key: HashMap<String, usize>,
    links: Vec<Link>,
    /// Details of links, which there's no place for.
    link_details: Vec<String>,
    pub problems: Problems,
}

impl Builder {
    /// Add a node, or find it if it's already there.
    pub fn node(&mut self, id: &str) -> Result<u32, String> {
        let id = id.trim();
        if id.len() > MAX_ID {
            return Err("a node's id is far too long".into());
        }
        if let Some(&node) = self.by_id.get(id) {
            self.problems
                .add(|| format!("the node {id:?} is in the file more than once"));
            return Ok(node);
        }
        let node = u32::try_from(self.ids.len()).map_err(|_| "there are too many nodes")?;
        self.by_id.insert(id.into(), node);
        self.ids.push(id.into());
        self.labels.push(String::new());
        Ok(node)
    }

    /// What the file calls a node.
    pub fn id(&self, node: u32) -> &str {
        &self.ids[node as usize]
    }

    /// Say what to call a node. The first that says anything counts.
    pub fn label(&mut self, node: u32, text: &str) {
        let label = &mut self.labels[node as usize];
        if label.is_empty() && !is_missing(text.trim()) {
            // Names are on one line everywhere.
            *label = text.split_whitespace().collect::<Vec<_>>().join(" ");
        }
    }

    /// The column for a detail. `key` is what the file itself calls it, and `name`
    /// what people do.
    pub fn column(&mut self, key: &str, name: &str) -> usize {
        if let Some(&column) = self.by_key.get(key) {
            return column;
        }
        self.by_key.insert(key.into(), self.columns.len());
        self.columns.push(Details {
            name: name.into(),
            cells: Vec::new(),
            default: String::new(),
        });
        self.columns.len() - 1
    }

    /// What nodes have when they don't say.
    pub fn set_default(&mut self, column: usize, text: &str) {
        self.columns[column].default = text.trim().into();
    }

    /// Give a node a detail.
    pub fn detail(&mut self, node: u32, column: usize, text: &str) {
        let text = text.trim();
        if is_missing(text) {
            return;
        }
        let details = &mut self.columns[column];
        if details.cells.len() <= node as usize {
            details.cells.resize(node as usize + 1, String::new());
        }
        details.cells[node as usize] = text.into();
    }

    /// Add a link. Its nodes may come later.
    pub fn link(&mut self, link: Link) {
        self.links.push(link);
    }

    /// A link has a detail that can't be kept.
    pub fn link_detail(&mut self, name: &str) {
        if !self.link_details.iter().any(|n| n == name) {
            self.link_details.push(name.into());
        }
    }

    /// Check everything, and make the network.
    pub fn finish(mut self) -> Result<Import, String> {
        // Some files only have links.
        if self.ids.is_empty() {
            let links = std::mem::take(&mut self.links);
            for id in links.iter().flat_map(|l| &l.ends) {
                if !id.is_empty() && !self.by_id.contains_key(id.trim()) {
                    self.node(id)?;
                }
            }
            self.links = links;
        }
        if self.ids.is_empty() {
            return Err("there are no nodes in this file".into());
        }
        let count = self.ids.len();
        for details in &mut self.columns {
            details.cells.resize(count, String::new());
            if !details.default.is_empty() {
                let empty = details.cells.iter_mut().filter(|c| c.is_empty());
                empty.for_each(|c| c.clone_from(&details.default));
            }
        }
        let names = self.names();
        let (ends, strengths, is_directed) = self.resolve_links();
        if !self.link_details.is_empty() {
            let list = self.link_details.join(", ");
            self.problems
                .add(|| format!("Links have details that aren't read: {list}"));
        }

        let mut taken = HashSet::new();
        let mut columns = Vec::new();
        if names != self.ids {
            // To find it again in the file.
            self.columns.insert(
                0,
                Details {
                    name: "id".into(),
                    cells: self.ids,
                    default: String::new(),
                },
            );
        }
        for details in self.columns {
            // Nobody has it, or it only repeats the names.
            if details.cells.iter().all(String::is_empty) || details.cells == names {
                continue;
            }
            let plain = match details.name.trim() {
                "" => "detail",
                name => name,
            };
            let mut name = plain.to_string();
            let mut number = 2;
            while !taken.insert(name.clone()) {
                name = format!("{plain} {number}");
                number += 1;
            }
            columns.push(Column {
                values: recognize(
                    &name,
                    "node",
                    &details.cells.iter().collect(),
                    &mut self.problems,
                ),
                name,
            });
        }
        let graph = Graph::new(count as u32, ends).map_err(|e| e.to_string())?;
        Ok(Import {
            network: Network::new(graph, names, strengths, columns)?,
            problems: self.problems,
            names_are: None,
            rows: None,
            tables: None,
            is_directed,
        })
    }

    /// A unique name for each node: its label if it has one, or else its id.
    fn names(&mut self) -> Vec<String> {
        if self.labels.iter().all(String::is_empty) {
            // Then a detail may do.
            let called = |wanted: &&str| {
                let mut columns = self.columns.iter();
                columns.position(|c| c.name.eq_ignore_ascii_case(wanted))
            };
            if let Some(column) = NAMES.iter().find_map(called) {
                let cells = self.columns[column].cells.clone();
                (0u32..)
                    .zip(&cells)
                    .for_each(|(n, text)| self.label(n, text));
            }
        }
        let mut times: HashMap<String, u32> = HashMap::new();
        let short = |label: &str| label.chars().take(MAX_NAME).collect::<String>();
        for label in self.labels.iter().filter(|l| !l.is_empty()) {
            *times.entry(short(label)).or_default() += 1;
        }
        let mut taken: HashSet<String> = HashSet::new();
        let nodes = self.labels.iter().zip(&self.ids);
        nodes
            .map(|(label, id)| {
                let label = short(label);
                let plain = match times.get(&label) {
                    None => id.clone(),
                    Some(1) => label,
                    // The id tells them apart, and stays the same between versions.
                    Some(_) => format!("{label} ({id})"),
                };
                let mut name = plain.clone();
                let mut number = 2;
                while !taken.insert(name.clone()) {
                    name = format!("{plain} {number}");
                    number += 1;
                }
                name
            })
            .collect()
    }

    /// Find the nodes that links are between, and leave out links that make no sense.
    /// Also tells whether links have a direction.
    fn resolve_links(&mut self) -> (Vec<[u32; 2]>, Vec<f32>, bool) {
        // Some files give names where others give ids. Only names that one node has
        // will do.
        let mut by_label: HashMap<&str, Option<u32>> = HashMap::new();
        for (node, label) in (0u32..).zip(&self.labels) {
            by_label
                .entry(label)
                .and_modify(|found| *found = None)
                .or_insert(Some(node));
        }
        let find = |id: &str| {
            let id = id.trim();
            if id.is_empty() {
                return Err("it doesn't say what it links".to_string());
            }
            let found = self.by_id.get(id).copied();
            found
                .or_else(|| by_label.get(id).copied().flatten())
                .ok_or(format!("there's no node {id:?}"))
        };
        let (mut ends, mut strengths) = (Vec::new(), Vec::new());
        let (mut directed, mut undirected) = (0usize, 0usize);
        for (number, link) in (1..).zip(&self.links) {
            // Rust: a closure so `?` can leave this link without leaving the function.
            let read = (|| {
                let both = [find(&link.ends[0])?, find(&link.ends[1])?];
                let strength = match link.strength.as_deref().map(str::trim) {
                    None | Some("") => 1.0,
                    Some(text) => {
                        let number = text.parse::<f32>().ok();
                        number
                            .filter(|n| n.is_finite() && *n >= 0.0)
                            .ok_or(format!("the strength {text:?} isn't a number, 0 or more"))?
                    }
                };
                Ok::<_, String>((both, strength))
            })();
            match read {
                Ok((both, strength)) => {
                    ends.push(both);
                    strengths.push(strength);
                    *(if link.is_directed {
                        &mut directed
                    } else {
                        &mut undirected
                    }) += 1;
                }
                Err(why) => self.problems.add(|| format!("link {number}: {why}")),
            }
        }
        if directed > 0 && undirected > 0 {
            self.problems.add(|| {
                format!(
                    "{undirected} links have no direction, but the rest do. They're read as \
                     going from their first node to their second."
                )
            });
        }
        (ends, strengths, directed > 0 || undirected == 0)
    }
}
