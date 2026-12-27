//! What doesn't fit, with reasons in words. How odd each node is and how many odd
//! links it has are kept as two columns of the network.

use std::collections::BTreeMap;

use da_analysis::odd::{NONE, Odd, OddLink, OddNode, Search};
use da_core::{Network, Values};

use crate::columns::put;

const TITLES: [&str; 2] = ["odd links", "oddness"];

/// What doesn't fit in a network, and what it was compared with.
#[derive(Clone, Debug, PartialEq)]
pub struct Oddities {
    /// The column that says which group each node is in.
    pub by: usize,
    /// The columns with how many odd links each node has, and how odd it is itself.
    pub columns: [usize; 2],
    /// Links or groups have changed since.
    pub outdated: bool,
    /// What was found, most surprising first.
    pub odd: Odd,
    /// What the groups are called.
    names: Vec<String>,
}

/// The groups in a column of words: their names, and each node's place in those.
fn groups(network: &Network, by: usize) -> (Vec<String>, Vec<u32>) {
    let Values::Text(values) = &network.columns[by].values else {
        return (Vec::new(), vec![NONE; network.names.len()]);
    };
    let used = values.commonest();
    let mut names: Vec<String> = used.iter().map(|(name, _)| name.to_string()).collect();
    names.sort_unstable();
    // Rust: `as_str`, since `binary_search` on Strings wants another String.
    let place = |v: &str| names.binary_search_by(|n| n.as_str().cmp(v)).ok();
    let of = values.map(|v| place(v).map_or(NONE, |i| i as u32));
    (names, of)
}

/// Look for what doesn't fit the groups in a column.
pub fn search(network: &Network, by: usize) -> Odd {
    Search::default().run(&network.graph, &groups(network, by).1)
}

impl Oddities {
    /// Add what was found to a network, in place of what `old` describes.
    pub fn add(network: &mut Network, old: Option<&Oddities>, found: Odd, by: usize) -> Self {
        let mut links = vec![0u32; network.names.len()];
        for end in found.links.iter().flat_map(|l| l.ends) {
            links[end as usize] += 1;
        }
        // Blank for all that's normal, so that what's odd is easy to spot.
        let links = links.iter().map(|&n| (n > 0).then_some(n as f64));
        let mut oddness = vec![None; network.names.len()];
        for node in &found.nodes {
            oddness[node.node as usize] = Some((node.surprise * 10.0).round() / 10.0);
        }
        let values = [Values::Number(links.collect()), Values::Number(oddness)];
        let columns = put(network, old.map(|o| o.columns), TITLES, values);
        Self {
            by,
            columns,
            outdated: false,
            odd: found,
            names: groups(network, by).0,
        }
    }

    /// What a group is called.
    fn name(&self, group: u32) -> &str {
        self.names.get(group as usize).map_or("", String::as_str)
    }

    /// The group a node is in, as in the column.
    fn group_of<'a>(&self, network: &'a Network, node: u32) -> &'a str {
        match &network.columns[self.by].values {
            Values::Text(values) => &values[node as usize],
            _ => "",
        }
    }

    /// Why a link is odd.
    pub fn why_link(&self, network: &Network, link: &OddLink) -> String {
        let [a, b] = link.ends.map(|n| self.group_of(network, n));
        let usual = about(link.usual);
        let mut why = match link.links {
            1 => format!("The only link between {a} and {b}"),
            n => format!("One of only {n} links between {a} and {b}"),
        };
        why += &format!(", where about {usual} would be usual.");
        why += &match link.shared {
            0 => " They have no neighbours in common.".to_string(),
            1 => " They have 1 neighbour in common.".to_string(),
            n => format!(" They have {n} neighbours in common."),
        };
        why
    }

    /// Why a node is odd.
    pub fn why_node(&self, network: &Network, node: &OddNode) -> String {
        let own = self.group_of(network, node.node);
        let (group, most) = node.mostly;
        format!(
            "{} of the {} nodes it's linked to are outside {own}, where {:.0}% is usual. \
             {most} are in {}.",
            node.outside,
            node.links,
            node.usual * 100.0,
            self.name(group)
        )
    }

    /// Why a node is odd, if it is.
    pub fn about(&self, network: &Network, node: u32) -> Option<String> {
        let found = self.odd.nodes.iter().find(|n| n.node == node)?;
        Some(self.why_node(network, found))
    }

    /// The odd links of a node.
    pub fn links_of(&self, node: u32) -> impl Iterator<Item = &OddLink> {
        self.odd
            .links
            .iter()
            .filter(move |l| l.ends.contains(&node))
    }

    /// Write down what it was compared with, for project files.
    pub fn save(&self, network: &Network, mut put: impl FnMut(&str, String)) {
        for (i, &column) in self.columns.iter().enumerate() {
            put(&format!("odd {i}"), network.columns[column].name.clone());
        }
        put("odd by", network.columns[self.by].name.clone());
        put("odd outdated", self.outdated.to_string());
    }

    /// The reverse of [`Self::save`]. `None` if there's none or it's senseless.
    pub fn restore(network: &Network, view: &BTreeMap<String, String>) -> Option<Self> {
        let place = |key: &str| {
            let name = view.get(key)?;
            network.columns.iter().position(|c| c.name == *name)
        };
        let columns = [place("odd 0")?, place("odd 1")?];
        let by = place("odd by")?;
        let is_number = |c: usize| matches!(network.columns[c].values, Values::Number(_));
        if !columns.into_iter().all(is_number) || is_number(by) {
            return None;
        }
        let outdated = view.get("odd outdated").is_some_and(|v| v == "true");
        Some(Self {
            by,
            columns,
            outdated,
            // Quick to work out again, unless it'd be about other links or groups.
            odd: match outdated {
                false => search(network, by),
                true => Odd::default(),
            },
            names: groups(network, by).0,
        })
    }
}

/// A number that's an estimate anyway: whole, unless it's small.
fn about(value: f64) -> String {
    if value < 10.0 {
        format!("{value:.1}")
    } else {
        format!("{value:.0}")
    }
}

#[cfg(test)]
mod tests {
    use da_core::{Column, Graph};

    use super::*;

    /// Four groups of 40 nodes, in two pairs with many links between them. One
    /// link goes from the first pair to the second.
    fn network() -> Network {
        let mut links = vec![[0, 159]];
        for n in 0..40u32 {
            for step in 1..=3 {
                let next = (n + step) % 40;
                links.extend([[n, next], [n + 40, next + 40]]);
                links.extend([[n + 80, next + 80], [n + 120, next + 120]]);
            }
            links.extend([[n, n + 40], [n + 80, n + 120]]);
        }
        let group = |n: u32| ["a", "b", "c", "d"][n as usize / 40].to_string();
        let count = links.len();
        Network::new(
            Graph::new(160, links).unwrap(),
            (0..160).map(|n| format!("n{n}")).collect(),
            vec![1.0; count],
            vec![Column {
                name: "team".into(),
                values: Values::Text((0..160).map(group).collect()),
            }],
        )
        .unwrap()
    }

    fn found(network: &mut Network) -> Oddities {
        let odd = search(network, 0);
        Oddities::add(network, None, odd, 0)
    }

    #[test]
    fn explains_what_it_found() {
        let mut n = network();
        let odd = found(&mut n);
        assert_eq!(odd.odd.links.len(), 1);
        let why = odd.why_link(&n, &odd.odd.links[0]);
        assert!(
            why.starts_with("The only link between a and d, where about "),
            "{why}"
        );
        assert!(why.ends_with("no neighbours in common."), "{why}");
        assert_eq!(n.columns[odd.columns[0]].values.show(159), "1");
        assert_eq!(n.columns[odd.columns[0]].values.show(1), "");
        assert_eq!((odd.links_of(0).count(), odd.links_of(1).count()), (1, 0));
        assert_eq!(odd.about(&n, 0), None);
        let node = OddNode {
            node: 0,
            links: 9,
            outside: 8,
            usual: 0.152,
            mostly: (3, 5),
            surprise: 4.0,
        };
        let why = odd.why_node(&n, &node);
        let expected = "8 of the 9 nodes it's linked to are outside a, where 15% is usual. \
                        5 are in d.";
        assert_eq!(why, expected);
    }

    #[test]
    fn comes_back_from_a_project_file() {
        let mut n = network();
        let mut odd = found(&mut n);
        let save = |odd: &Oddities| {
            let mut view = BTreeMap::new();
            odd.save(&n, |name, value| {
                view.insert(name.to_string(), value);
            });
            view
        };
        assert_eq!(Oddities::restore(&n, &save(&odd)), Some(odd.clone()));
        assert_eq!(Oddities::restore(&n, &BTreeMap::new()), None);
        odd.outdated = true;
        let restored = Oddities::restore(&n, &save(&odd)).unwrap();
        assert!(restored.outdated && restored.odd.links.is_empty());
    }
}
