//! Reads GEXF, which Gephi writes.

use std::collections::HashMap;

use crate::Import;
use crate::builder::{Builder, Link, is_strength};
use crate::xml::{self, Attributes, Piece};

/// What's being read.
#[derive(Default)]
struct State {
    is_directed: bool,
    /// Whether the details being listed are those of links.
    of_links: bool,
    /// The names of links' details.
    link_keys: HashMap<String, String>,
    /// The nodes' column whose default is being read.
    column: Option<usize>,
    nodes: Vec<u32>,
    link: Option<(Link, bool)>,
    /// Whether something changes over time.
    changes: bool,
}

/// Read a GEXF file.
pub fn read(text: &str) -> Result<Import, String> {
    let mut all = Builder::default();
    let mut state = State::default();
    let mut is_gexf = false;
    xml::read(text, |piece| match piece {
        Piece::Open(name, attributes) => {
            is_gexf |= name == "gexf";
            open(&mut all, &mut state, name, attributes)
        }
        Piece::Close(name, text) => {
            close(&mut all, &mut state, name, text);
            Ok(())
        }
    })?;
    if !is_gexf {
        return Err("it isn't GEXF".into());
    }
    if state.changes {
        all.problems.add(|| {
            "Some of it changes over time. Only the last value of each detail is read.".into()
        });
    }
    all.finish()
}

fn open(all: &mut Builder, s: &mut State, name: &str, a: &Attributes) -> Result<(), String> {
    let get = |name: &str| a.get(name).unwrap_or_default().to_string();
    let own = |all: &mut Builder, node: u32, name: &str| {
        if let Some(text) = a.get(name) {
            let column = all.column(&format!("\0{name}"), name);
            all.detail(node, column, text);
        }
    };
    match name {
        // Links are undirected unless it says so.
        "graph" => s.is_directed = a.get("defaultedgetype").is_some_and(|t| t != "undirected"),
        "attributes" => s.of_links = a.get("class") == Some("edge"),
        "attribute" => {
            let id = get("id");
            let title = a.get("title").unwrap_or(&id).to_string();
            if s.of_links {
                s.link_keys.insert(id, title);
            } else {
                s.column = Some(all.column(&id, &title));
            }
        }
        "node" => {
            let Some(id) = a.get("id") else {
                return Err("a node has no id".into());
            };
            let node = all.node(id)?;
            all.label(node, a.get("label").unwrap_or_default());
            let outer = s.nodes.last().map(|&n| all.id(n).to_string());
            if let Some(outer) = outer.or(a.get("pid").map(String::from)) {
                let column = all.column("\0inside", "inside");
                all.detail(node, column, &outer);
            }
            // When it was there.
            ["start", "end"].iter().for_each(|w| own(all, node, w));
            s.nodes.push(node);
        }
        "edge" => {
            let kind = a.get("type");
            let link = Link {
                ends: [get("source"), get("target")],
                strength: a.get("weight").map(String::from),
                is_directed: kind.map_or(s.is_directed, |t| t != "undirected"),
            };
            if a.get("label").is_some_and(|l| !l.is_empty()) {
                all.link_detail("label");
            }
            s.link = Some((link, kind == Some("mutual")));
        }
        // Older files say "id" where newer ones say "for".
        "attvalue" => {
            s.changes |= ["start", "end", "timestamp"]
                .iter()
                .any(|w| a.get(w).is_some());
            let key = a.get("for").or(a.get("id")).unwrap_or_default();
            let value = a.get("value").unwrap_or_default();
            if let Some((link, _)) = &mut s.link {
                let name = s.link_keys.get(key).map_or(key, String::as_str);
                if !is_strength(name) {
                    all.link_detail(name);
                } else if link.strength.is_none() {
                    link.strength = Some(value.into());
                }
            } else if let Some(&node) = s.nodes.last() {
                let column = all.column(key, key);
                all.detail(node, column, value);
            }
        }
        "spell" => s.changes = true,
        // Where Gephi put it. The axes can use these.
        "position" => {
            if let (Some(&node), None) = (s.nodes.last(), &s.link) {
                ["x", "y", "z"].iter().for_each(|w| own(all, node, w));
            }
        }
        _ => {}
    }
    Ok(())
}

fn close(all: &mut Builder, s: &mut State, name: &str, text: &str) {
    match name {
        "default" => {
            if let Some(column) = s.column {
                all.set_default(column, text);
            }
        }
        "attribute" => s.column = None,
        "node" => {
            s.nodes.pop();
        }
        "edge" => {
            if let Some((link, is_mutual)) = s.link.take() {
                if is_mutual {
                    let [a, b] = link.ends.clone();
                    all.link(Link {
                        ends: [b, a],
                        ..link.clone()
                    });
                }
                all.link(link);
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGES: &str = r#"<gexf xmlns="http://gexf.net/1.3" xmlns:viz="http://gexf.net/1.3/viz">
<graph defaultedgetype="directed">
<attributes class="node"><attribute id="0" title="url" type="string"/>
<attribute id="1" title="is new" type="boolean"><default>true</default></attribute></attributes>
<attributes class="edge"><attribute id="0" title="kind" type="string"/></attributes>
<nodes>
<node id="7" label="Gephi" start="2009-03-01"><attvalues><attvalue for="0" value="https://gephi.org"/>
<attvalue for="1" value="false"/></attvalues><viz:position x="1.5" y="-2" z="0"/></node>
<node id="8" label="Webatlas" start="2010-01-05"><viz:position x="3" y="4" z="0"/></node>
</nodes>
<edges><edge id="0" source="7" target="8" weight="3"/>
<edge id="1" source="7" target="8" type="mutual"><attvalues><attvalue for="0" value="x"/></attvalues></edge>
</edges></graph></gexf>"#;

    #[test]
    fn reads_nodes_links_details_and_places() {
        let import = read(PAGES).unwrap();
        let n = import.network;
        assert_eq!(n.names, ["Gephi", "Webatlas"]);
        assert_eq!(n.graph.links(), [[0, 1], [1, 0], [0, 1]]);
        assert_eq!(n.strength, [3.0, 1.0, 1.0]);
        assert!(import.is_directed);
        let shown = |name: &str, node| {
            let column = n.columns.iter().find(|c| c.name == name);
            column.map(|c| c.values.show(node)).unwrap_or_default()
        };
        assert_eq!(shown("id", 1), "8");
        assert_eq!(shown("url", 0), "https://gephi.org");
        assert_eq!([shown("is new", 0), shown("is new", 1)], ["false", "true"]);
        assert_eq!([shown("x", 0), shown("y", 1)], ["1.5", "4"]);
        assert_eq!(shown("start", 1), "2010-01-05");
        assert_eq!(import.problems.count, 1, "{:?}", import.problems);
        assert!(import.problems.messages[0].contains("kind"));
    }

    #[test]
    fn says_when_time_is_lost_and_links_are_undirected() {
        let text = r#"<gexf><graph mode="dynamic"><nodes><node id="a"><attvalues>
<attvalue for="s" value="1" start="1"/><attvalue for="s" value="2" start="2"/></attvalues></node>
<node id="b"/></nodes><edges><edge source="a" target="b"/></edges></graph></gexf>"#;
        let import = read(text).unwrap();
        assert!(!import.is_directed);
        assert_eq!(import.network.columns[0].values.show(0), "2");
        assert!(import.problems.messages[0].contains("over time"));
        assert!(read("<graphml/>").is_err());
    }
}
