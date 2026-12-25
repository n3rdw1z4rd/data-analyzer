//! Communities that were found, kept as two columns of the network. That way they
//! can colour nodes, go along an axis, be searched for and be saved like any
//! other detail.

use std::collections::BTreeMap;

use da_analysis::communities::{Communities, NONE, Search, typical};
use da_core::{Column, Network, Summary, Values};

/// What the columns are called.
const COMMUNITY: &str = "found community";
const CERTAINTY: &str = "community certainty";

/// One community, for a list.
#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    /// Its number and its busiest node, as in the column.
    pub name: String,
    /// How many nodes it has.
    pub size: u32,
    /// How much of it comes back when the search is repeated, from 0 to 1.
    pub certainty: f64,
    /// What most of its nodes share and few others do, in words.
    pub shared: Option<String>,
}

/// The communities of a network, and how they were found.
#[derive(Clone, Debug, PartialEq)]
pub struct Groups {
    /// The column that says which one each node is in.
    pub column: usize,
    /// The column with how certain that is.
    pub certainty: usize,
    /// How they were looked for.
    pub search: Search,
    /// How much more is linked inside them than chance would give.
    pub score: f64,
    /// The same for shuffled links.
    pub shuffled: f64,
    /// The links have changed since.
    pub outdated: bool,
    /// Largest first.
    pub list: Vec<Group>,
}

impl Groups {
    /// Add communities to a network, in place of any that `old` describes.
    pub fn add(
        network: &mut Network,
        old: Option<&Groups>,
        found: &Communities,
        search: Search,
    ) -> Self {
        let names = names(network, found);
        let name = |&c: &u32| names.get(c as usize).cloned().unwrap_or_default();
        let certainty = found.of.iter().zip(&found.certainty);
        let columns = [
            Values::Text(found.of.iter().map(name).collect()),
            // Rounded, so it reads well: 0.87 rather than 0.8699999.
            Values::Number(
                certainty
                    .map(|(&c, &sure)| (c != NONE).then(|| (sure as f64 * 100.0).round() / 100.0))
                    .collect(),
            ),
        ];
        let titles = [COMMUNITY, CERTAINTY];
        let places = old.map(|old| [old.column, old.certainty]);
        let mut at = [0; 2];
        for (i, values) in columns.into_iter().enumerate() {
            at[i] = match places {
                // In the same place, so whatever refers to it still does.
                Some(places) => {
                    network.columns[places[i]].values = values;
                    places[i]
                }
                None => {
                    let name = unused(network, titles[i]);
                    network.columns.push(Column { name, values });
                    network.columns.len() - 1
                }
            };
        }
        let mut groups = Self {
            column: at[0],
            certainty: at[1],
            search,
            score: found.score,
            shuffled: found.shuffled,
            outdated: false,
            list: Vec::new(),
        };
        let summaries: Vec<Summary> = network.columns.iter().map(|c| c.values.summary()).collect();
        groups.describe(network, &summaries);
        groups
    }

    /// List the communities, going by the columns.
    fn describe(&mut self, network: &Network, summaries: &[Summary]) {
        let columns = &network.columns;
        let (Values::Text(names), Values::Number(sure)) = (
            &columns[self.column].values,
            &columns[self.certainty].values,
        ) else {
            return;
        };
        // They're numbered from the largest, so in order of name they are too.
        let mut found: BTreeMap<&str, (u32, f64)> = BTreeMap::new();
        for (name, sure) in names.iter().zip(sure).filter(|(n, _)| !n.is_empty()) {
            let (size, sum) = found.entry(name).or_default();
            *size += 1;
            *sum += sure.unwrap_or(0.0);
        }
        let number: BTreeMap<&str, u32> = found.keys().copied().zip(0..).collect();
        let of = names.iter().map(|n| number.get(n.as_str()).copied());
        let of: Vec<u32> = of.map(|c| c.unwrap_or(NONE)).collect();
        let skip = [self.column, self.certainty];
        let shared = typical(network, summaries, &of, found.len(), &skip);
        let group = |((&name, &(size, sum)), shared): ((&&str, &(u32, f64)), _)| Group {
            name: name.into(),
            size,
            certainty: sum / size as f64,
            shared: Option::map(shared, |s: da_analysis::communities::Shared| {
                let share = (s.share * 100.0).floor();
                format!("{share}% {}: {}", columns[s.column].name, s.value)
            }),
        };
        self.list = found.iter().zip(shared).map(group).collect();
    }

    /// Whether the groups are hardly better than those among shuffled links.
    pub fn is_chance(&self) -> bool {
        self.score < self.shuffled + 0.05
    }

    /// Write down how they were found, for project files.
    pub fn save(&self, network: &Network, mut put: impl FnMut(&str, String)) {
        put("communities", network.columns[self.column].name.clone());
        let certainty = network.columns[self.certainty].name.clone();
        put("communities certainty", certainty);
        put("communities detail", self.search.detail.to_string());
        put("communities starts", self.search.starts.to_string());
        put("communities shuffles", self.search.shuffles.to_string());
        put("communities seed", self.search.seed.to_string());
        put("communities score", self.score.to_string());
        put("communities shuffled score", self.shuffled.to_string());
        put("communities outdated", self.outdated.to_string());
    }

    /// The reverse of [`Self::save`]. `None` if there are none or it's senseless.
    pub fn restore(
        network: &Network,
        summaries: &[Summary],
        view: &BTreeMap<String, String>,
    ) -> Option<Self> {
        let find = |name: &str| {
            let name = view.get(name)?;
            network.columns.iter().position(|c| c.name == *name)
        };
        let number = |name: &str| view.get(name)?.parse().ok().filter(|v: &f64| v.is_finite());
        let whole = |name: &str| view.get(name)?.parse::<u32>().ok();
        let (column, certainty) = (find("communities")?, find("communities certainty")?);
        let columns = &network.columns;
        let fits = matches!(columns[column].values, Values::Text(_))
            && matches!(columns[certainty].values, Values::Number(_));
        let mut groups = fits.then_some(Self {
            column,
            certainty,
            search: Search {
                detail: number("communities detail")?,
                starts: whole("communities starts")?,
                shuffles: whole("communities shuffles")?,
                seed: view.get("communities seed")?.parse().ok()?,
            },
            score: number("communities score")?,
            shuffled: number("communities shuffled score")?,
            outdated: view
                .get("communities outdated")
                .is_some_and(|v| v == "true"),
            list: Vec::new(),
        })?;
        groups.describe(network, summaries);
        Some(groups)
    }
}

/// A name for each community: its number and its busiest node, "03 Frankfurt".
fn names(network: &Network, found: &Communities) -> Vec<String> {
    let mut busiest: Vec<Option<u32>> = vec![None; found.sizes.len()];
    for (&c, node) in found.of.iter().zip(0..).filter(|(c, _)| **c != NONE) {
        let best = &mut busiest[c as usize];
        if best.is_none_or(|b| network.degree(node) > network.degree(b)) {
            *best = Some(node);
        }
    }
    // As many digits as the last needs, so they sort in order.
    let digits = busiest.len().to_string().len();
    let name = |(node, i): (&Option<u32>, usize)| {
        let node = node.map_or("", |n| network.names[n as usize].as_str());
        format!("{i:0digits$} {node}")
    };
    busiest.iter().zip(1..).map(name).collect()
}

/// `name`, with a number if the network already has a column of that name.
fn unused(network: &Network, name: &str) -> String {
    let is_free = |name: &String| network.columns.iter().all(|c| c.name != *name);
    let numbered = (2..).map(|i| format!("{name} {i}"));
    let mut names = std::iter::once(name.to_string()).chain(numbered);
    names.find(is_free).expect("numbers never run out")
}

#[cfg(test)]
mod tests {
    use da_core::Graph;

    use super::*;

    /// Two triangles joined by one link, and a node apart.
    fn network() -> Network {
        let links = vec![[0, 1], [1, 2], [2, 0], [3, 4], [4, 5], [5, 3], [2, 3]];
        let sides = ["left", "left", "left", "right", "right", "right", "left"];
        let mut network = Network::new(
            Graph::new(7, links).unwrap(),
            ["a", "b", "c", "d", "e", "f", "g"].map(String::from).into(),
            vec![1.0; 7],
            vec![Column {
                name: "side".into(),
                values: Values::Text(sides.map(String::from).into()),
            }],
        )
        .unwrap();
        // A file may have a column of the same name.
        let mut column = network.columns[0].clone();
        column.name = COMMUNITY.into();
        network.columns.push(column);
        network
    }

    fn find(network: &Network, search: Search) -> Communities {
        search.run(network, || true).unwrap()
    }

    #[test]
    fn adds_columns_and_describes_them() {
        let mut n = network();
        let search = Search::default();
        let found = find(&n, search);
        let groups = Groups::add(&mut n, None, &found, search);
        let names: Vec<&str> = n.columns.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(
            names,
            ["side", COMMUNITY, "found community 2", CERTAINTY],
            "the file's own column stays"
        );
        assert_eq!(groups.column, 2);
        // Named after the nodes that join the two.
        let shown: Vec<String> = (0..7).map(|i| n.columns[2].values.show(i)).collect();
        assert_eq!(shown, ["1 c", "1 c", "1 c", "2 d", "2 d", "2 d", ""]);
        assert_eq!(n.columns[3].values.show(6), "");
        assert_eq!((groups.list.len(), groups.list[0].size), (2, 3));
        let shared = groups.list[1].shared.as_deref();
        assert_eq!(shared, Some("100% side: right"));

        // Looking again replaces them, and leaves the rest alone.
        let search = Search {
            detail: 0.01,
            ..search
        };
        let found = find(&n, search);
        let again = Groups::add(&mut n, Some(&groups), &found, search);
        assert_eq!((again.column, n.columns.len()), (2, 4));
        assert_eq!(again.list.len(), 1);
    }

    #[test]
    fn come_back_from_a_project_file() {
        let mut n = network();
        let search = Search {
            detail: 1.5,
            ..Search::default()
        };
        let found = find(&n, search);
        let mut groups = Groups::add(&mut n, None, &found, search);
        groups.outdated = true;
        let mut view = BTreeMap::new();
        groups.save(&n, |name, value| {
            view.insert(name.to_string(), value);
        });
        let summaries: Vec<Summary> = n.columns.iter().map(|c| c.values.summary()).collect();
        let read = |view: &BTreeMap<_, _>| Groups::restore(&n, &summaries, view);
        assert_eq!(read(&view), Some(groups));
        assert_eq!(read(&BTreeMap::new()), None);
        // A column of the wrong type.
        view.insert("communities".into(), CERTAINTY.into());
        assert_eq!(read(&view), None);
    }

    #[test]
    fn names_sort_in_order() {
        let n = Network::new(
            Graph::new(20, vec![]).unwrap(),
            (0..20).map(|i| format!("n{i}")).collect(),
            vec![],
            vec![],
        )
        .unwrap();
        let found = Communities {
            of: (0..20).map(|i| i / 2).collect(),
            certainty: vec![1.0; 20],
            sizes: vec![2; 10],
            score: 0.0,
            shuffled: 0.0,
        };
        let names = names(&n, &found);
        assert_eq!((names[0].as_str(), names[9].as_str()), ("01 n0", "10 n18"));
        assert!(names.is_sorted());
    }
}
