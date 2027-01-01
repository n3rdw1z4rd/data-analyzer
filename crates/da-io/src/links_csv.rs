//! Reads a network from a table with one link per row.
//!
//! The first row names the columns. `source` and `target` (or `from` and `to`)
//! hold the names of the nodes; otherwise the first two columns do. A `weight`
//! or `strength` column is optional. Nodes are whatever the links mention.

use std::collections::HashMap;

use da_core::{Graph, Network};

use crate::{Import, Problems};

const SOURCE: [&str; 4] = ["source", "from", "src", "start"];
const TARGET: [&str; 5] = ["target", "to", "dst", "dest", "end"];
const STRENGTH: [&str; 3] = ["weight", "strength", "value"];
/// Longer names are almost certainly a misread file.
const MAX_NAME: usize = 1_000;

/// Gives each new name the next node number.
#[derive(Default)]
struct Nodes {
    ids: HashMap<String, u32>,
    names: Vec<String>,
}

impl Nodes {
    fn id(&mut self, name: &str) -> Result<u32, String> {
        if let Some(&id) = self.ids.get(name) {
            return Ok(id);
        }
        let id = u32::try_from(self.names.len()).map_err(|_| "there are too many nodes")?;
        self.ids.insert(name.to_string(), id);
        self.names.push(name.to_string());
        Ok(id)
    }
}

/// The first column with one of these names.
fn find(headings: &csv::StringRecord, wanted: &[&str]) -> Option<usize> {
    let is_wanted = |h: &str| wanted.iter().any(|w| h.eq_ignore_ascii_case(w));
    headings.iter().position(is_wanted)
}

/// The columns that say where links start and end, judging by their names.
fn ends(headings: &csv::StringRecord) -> Option<(usize, usize)> {
    if let (Some(source), Some(target)) = (find(headings, &SOURCE), find(headings, &TARGET)) {
        return Some((source, target));
    }
    // Longer names too, like "source_page" and "target_page".
    let with_word = |wanted: &str| {
        headings.iter().position(|heading| {
            let mut words = heading.split(|c: char| !c.is_alphanumeric());
            words.any(|word| word.eq_ignore_ascii_case(wanted))
        })
    };
    Some((with_word("source")?, with_word("target")?)).filter(|(s, t)| s != t)
}

/// Whether a table with these headings looks like a list of links. One with just
/// two columns does, whatever they're called.
pub(crate) fn is_links(headings: &csv::StringRecord) -> bool {
    headings.len() == 2 || ends(headings).is_some()
}

/// Read rows separated by `separator`, a comma for CSV or a tab for TSV.
pub fn read(bytes: &[u8], separator: u8) -> Result<Import, String> {
    read_counting(bytes, separator, false)
}

/// Like [`read`]. Problems say which line they're on, or if `by_row`, which row below the
/// headings: a sheet has no lines.
pub(crate) fn read_counting(bytes: &[u8], separator: u8, by_row: bool) -> Result<Import, String> {
    let mut rows = crate::reader(bytes, separator);
    let headings = rows.headers().map_err(|e| e.to_string())?.clone();
    let (source, target) = match ends(&headings) {
        Some(ends) => ends,
        None if headings.len() >= 2 => (0, 1),
        None => return Err("it needs a source and a target column".into()),
    };
    let strength_at = find(&headings, &STRENGTH).filter(|&i| i != source && i != target);

    let mut problems = Problems::default();
    let mut nodes = Nodes::default();
    let (mut links, mut strengths) = (Vec::new(), Vec::new());
    let mut row = csv::ByteRecord::new();
    loop {
        let place = match by_row {
            true => format!("row {}", rows.position().record()),
            false => format!("line {}", rows.position().line()),
        };
        match rows.read_byte_record(&mut row) {
            Ok(true) => {}
            Ok(false) => break,
            Err(e) => return Err(e.to_string()),
        }
        // Rust: a closure so `?` can leave this row without leaving `read`.
        let parsed = (|| {
            let text = |i: usize, what: &str| {
                let bytes = row.get(i).filter(|b| !b.is_empty());
                let bytes = bytes.ok_or(format!("there's no {what}"))?;
                std::str::from_utf8(bytes).map_err(|_| format!("the {what} isn't valid text"))
            };
            let ends = [text(source, "source")?, text(target, "target")?];
            if ends.iter().any(|name| name.len() > MAX_NAME) {
                return Err("a name is far too long".to_string());
            }
            let strength = match strength_at {
                None => 1.0,
                Some(i) => {
                    let text = text(i, "strength")?;
                    let number = text.parse::<f32>().ok();
                    number
                        .filter(|n| n.is_finite() && *n >= 0.0)
                        .ok_or(format!("the strength {text:?} isn't a number, 0 or more"))?
                }
            };
            Ok((ends, strength))
        })();
        match parsed {
            Ok(([a, b], strength)) => {
                links.push([nodes.id(a)?, nodes.id(b)?]);
                strengths.push(strength);
            }
            Err(why) => problems.add(|| format!("{place}: {why}")),
        }
    }
    if links.is_empty() {
        return Err(match problems.messages.first() {
            Some(first) => format!("no links could be read; {first}"),
            None => "there are no links in this file".into(),
        });
    }
    let graph = Graph::new(nodes.names.len() as u32, links).map_err(|e| e.to_string())?;
    let network = Network::new(graph, nodes.names, strengths, vec![])?;
    Ok(Import {
        network,
        problems,
        names_are: None,
        rows: None,
        tables: None,
        is_directed: true,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_named_columns_in_any_order() {
        let text = "\u{feff}Weight, To, From\n2.5,b,a\n0,\"c, d\",b\n";
        let Import {
            network, problems, ..
        } = read(text.as_bytes(), b',').unwrap();
        assert_eq!(network.names, ["a", "b", "c, d"]);
        assert_eq!(network.graph.links(), [[0, 1], [1, 2]]);
        assert_eq!(network.strength, [2.5, 0.0]);
        assert_eq!(problems.count, 0);
    }

    #[test]
    fn falls_back_to_the_first_two_columns() {
        let network = read(b"person\tfriend\nann\tbo\n", b'\t').unwrap().network;
        assert_eq!(network.names, ["ann", "bo"]);
        assert_eq!(network.strength, [1.0]);
    }

    #[test]
    fn reports_bad_rows_and_keeps_the_rest() {
        let text =
            b"source,target,weight\na,b,1\na,,1\na\nb,c,lots\nb,c,-1\nb,c,NaN\n\xff,c,1\nc,a,3\n";
        let Import {
            network, problems, ..
        } = read(text, b',').unwrap();
        assert_eq!(network.graph.links(), [[0, 1], [2, 0]]);
        assert_eq!(problems.count, 6);
        assert_eq!(problems.messages[0], "line 3: there's no target");
        assert!(problems.messages[2].contains("\"lots\""), "{problems:?}");
    }

    #[test]
    fn explains_useless_files() {
        for bad in ["", "one\nx\n", "source,target\n"] {
            assert!(read(bad.as_bytes(), b',').is_err(), "{bad:?}");
        }
    }

    #[test]
    fn a_very_bad_file_keeps_few_messages() {
        let text = format!("a,b\nx,y\n{}", "x,\n".repeat(5_000));
        let problems = read(text.as_bytes(), b',').unwrap().problems;
        assert_eq!((problems.count, problems.messages.len()), (5_000, 100));
    }
}
