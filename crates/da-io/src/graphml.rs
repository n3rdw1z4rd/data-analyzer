//! Reads GraphML, which NetworkX, igraph, Gephi and yEd can all write.

use std::collections::HashMap;

use crate::Import;
use crate::builder::{Builder, Link, is_strength};
use crate::xml::{self, Attributes, Piece};

/// A detail that the file says there is.
struct Key {
    name: String,
    /// What it belongs to: `node`, `edge` or `all`.
    of: String,
    default: String,
}

/// What's being read.
#[derive(Default)]
struct State {
    keys: HashMap<String, Key>,
    /// The key whose default is being read.
    key: Option<String>,
    /// Whether links have a direction, in each graph that's open.
    graphs: Vec<bool>,
    /// The nodes that are open. Those of yEd can be inside others.
    nodes: Vec<u32>,
    link: Option<Link>,
    /// The key of the detail that's open.
    data: Option<String>,
}

/// Read a GraphML file.
pub fn read(text: &str) -> Result<Import, String> {
    let mut all = Builder::default();
    let mut state = State::default();
    let mut is_graph = false;
    xml::read(text, |piece| match piece {
        Piece::Open(name, attributes) => {
            is_graph |= name == "graph";
            open(&mut all, &mut state, name, attributes)
        }
        Piece::Close(name, text) => {
            close(&mut all, &mut state, name, text);
            Ok(())
        }
    })?;
    if !is_graph {
        return Err("it isn't GraphML: there's no graph in it".into());
    }
    all.finish()
}

fn open(all: &mut Builder, s: &mut State, name: &str, a: &Attributes) -> Result<(), String> {
    let get = |name: &str| a.get(name).unwrap_or_default().to_string();
    match name {
        "key" => {
            let id = get("id");
            let key = Key {
                name: a.get("attr.name").unwrap_or(&id).into(),
                of: a.get("for").unwrap_or("all").into(),
                default: String::new(),
            };
            s.keys.insert(id.clone(), key);
            s.key = Some(id);
        }
        "graph" => s.graphs.push(a.get("edgedefault") != Some("undirected")),
        "node" => {
            let Some(id) = a.get("id") else {
                return Err("a node has no id".into());
            };
            let node = all.node(id)?;
            if let Some(&outer) = s.nodes.last() {
                let column = all.column("\0inside", "inside");
                let outer = all.id(outer).to_string();
                all.detail(node, column, &outer);
            }
            s.nodes.push(node);
        }
        "edge" => {
            let is_directed = match a.get("directed") {
                Some(text) => text != "false",
                None => s.graphs.last().copied().unwrap_or(true),
            };
            s.link = Some(Link {
                ends: [get("source"), get("target")],
                strength: None,
                is_directed,
            });
        }
        "hyperedge" => all
            .problems
            .add(|| "a link between more than two nodes is left out".into()),
        "data" => s.data = Some(get("key")),
        _ => {}
    }
    Ok(())
}

fn close(all: &mut Builder, s: &mut State, name: &str, text: &str) {
    match name {
        "default" => {
            let key = s.key.as_ref().and_then(|k| s.keys.get_mut(k));
            if let Some(key) = key {
                key.default = text.trim().into();
            }
        }
        "key" => {
            let id = s.key.take().unwrap_or_default();
            if let Some(key) = s.keys.get(&id)
                && ["node", "all"].contains(&key.of.as_str())
            {
                let column = all.column(&id, &key.name);
                all.set_default(column, &key.default);
            }
        }
        "graph" => {
            s.graphs.pop();
        }
        "node" => {
            s.nodes.pop();
        }
        "edge" => {
            if let Some(mut link) = s.link.take() {
                if link.strength.is_none() {
                    let mut keys = s.keys.values();
                    let key = keys.find(|k| k.of != "node" && is_strength(&k.name));
                    link.strength = key.map(|k| k.default.clone());
                }
                all.link(link);
            }
        }
        // yEd writes how a node looks, and what it says is in there.
        "NodeLabel" => {
            if let (Some(&node), None) = (s.nodes.last(), &s.link) {
                all.label(node, text);
            }
        }
        "data" => {
            let id = s.data.take().unwrap_or_default();
            if text.trim().is_empty() {
                return;
            }
            let name = s.keys.get(&id).map_or(id.as_str(), |k| k.name.as_str());
            if let Some(link) = &mut s.link {
                if is_strength(name) {
                    link.strength = Some(text.into());
                } else {
                    all.link_detail(name);
                }
            } else if let Some(&node) = s.nodes.last() {
                let column = all.column(&id, name);
                all.detail(node, column, text);
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use da_core::Values;

    use super::*;

    const PEOPLE: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<graphml xmlns="http://graphml.graphdrawing.org/xmlns">
  <key id="d0" for="node" attr.name="name" attr.type="string"/>
  <key id="d1" for="node" attr.name="age" attr.type="int"><default>30</default></key>
  <key id="d2" for="edge" attr.name="weight" attr.type="double"/>
  <key id="d3" for="edge" attr.name="since" attr.type="int"/>
  <graph edgedefault="undirected">
    <edge source="n0" target="n1"><data key="d2">2.5</data><data key="d3">1999</data></edge>
    <node id="n0"><data key="d0">Ann &amp; Co</data><data key="d1">41</data></node>
    <node id="n1"><data key="d0">Bo</data></node>
    <node id="n2"><data key="d0">Bo</data></node>
    <edge source="n1" target="n2"/>
    <edge source="n1" target="n9"/>
    <edge source="n1" target="n2"><data key="d2">-1</data></edge>
  </graph>
</graphml>"#;

    #[test]
    fn reads_nodes_links_and_details() {
        let import = read(PEOPLE).unwrap();
        let n = import.network;
        assert_eq!(n.names, ["Ann & Co", "Bo (n1)", "Bo (n2)"]);
        assert_eq!(n.graph.links(), [[0, 1], [1, 2]]);
        assert_eq!(n.strength, [2.5, 1.0]);
        assert!(!import.is_directed);
        let columns: Vec<&str> = n.columns.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(columns, ["id", "name", "age"]);
        let ages = Values::Number(vec![Some(41.0), Some(30.0), Some(30.0)]);
        assert_eq!(n.columns[2].values, ages);
        let messages = import.problems.messages;
        assert_eq!(messages.len(), 3, "{messages:?}");
        assert!(messages[0].contains("n9") && messages[1].contains("-1"));
        assert!(messages[2].contains("since"));
    }

    #[test]
    fn reads_what_yed_draws() {
        let text = r#"<graphml xmlns:y="http://www.yworks.com/xml/graphml">
<key for="node" id="d6" yfiles.type="nodegraphics"/>
<graph edgedefault="directed"><node id="g"><data key="d6"><y:ShapeNode>
<y:NodeLabel>Billing
system</y:NodeLabel></y:ShapeNode></data><graph edgedefault="directed"><node id="a"/></graph>
</node><edge source="g" target="a"/></graph></graphml>"#;
        let import = read(text).unwrap();
        assert_eq!(import.network.names, ["Billing system", "a"]);
        assert!(import.is_directed);
        let inside = import.network.columns.iter().find(|c| c.name == "inside");
        assert_eq!(inside.unwrap().values.show(1), "g");
        assert_eq!(import.problems.count, 0, "{:?}", import.problems);
    }

    #[test]
    fn explains_useless_files() {
        for (bad, why) in [
            ("<html></html>", "isn't GraphML"),
            ("<graphml><graph></graph></graphml>", "no nodes"),
            ("<graphml><graph><node id='a'/>", "stops in the middle"),
            ("<graphml>\n<graph></node></graphml>", "line 2"),
        ] {
            let error = read(bad).unwrap_err();
            assert!(error.contains(why), "{error}");
        }
        // Entities that would grow without end are left alone.
        let bomb = "<!DOCTYPE g [<!ENTITY a \"xxxx\"><!ENTITY b \"&a;&a;\">]>\
                    <graphml><graph><node id='&b;'/></graph></graphml>";
        assert_eq!(read(bomb).unwrap().network.names, ["&b;"]);
    }
}
