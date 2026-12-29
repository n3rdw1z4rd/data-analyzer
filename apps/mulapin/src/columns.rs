//! Columns that hold what an analysis found. As ordinary details of the nodes,
//! they can be sorted, searched, put on an axis and saved like any other.

use da_core::{Column, Network, Values};

/// Add columns to a network and say where they are. If they were added before,
/// `old` says where, and they're replaced.
pub fn put<const N: usize>(
    network: &mut Network,
    old: Option<[usize; N]>,
    titles: [&str; N],
    values: [Values; N],
) -> [usize; N] {
    let mut at = [0; N];
    for (i, values) in values.into_iter().enumerate() {
        at[i] = match old {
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
    at
}

/// `name`, with a number if the network already has a column of that name.
fn unused(network: &Network, name: &str) -> String {
    let is_free = |name: &String| network.columns.iter().all(|c| c.name != *name);
    let numbered = (2..).map(|i| format!("{name} {i}"));
    let mut names = std::iter::once(name.to_string()).chain(numbered);
    names.find(is_free).expect("numbers never run out")
}
