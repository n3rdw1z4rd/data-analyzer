//! Reads networks in JSON, in the forms that D3, NetworkX, Cytoscape, vis.js,
//! graphology (Sigma) and the JSON Graph Format use. They all have a list of nodes and
//! a list of links, under slightly different names.

use serde_json::{Map, Value};

use crate::Import;
use crate::builder::{Builder, Link, is_strength};

const NODES: [&str; 2] = ["nodes", "vertices"];
const LINKS: [&str; 3] = ["links", "edges", "relationships"];
const SOURCE: [&str; 3] = ["source", "from", "src"];
const TARGET: [&str; 4] = ["target", "to", "dst", "dest"];
const ID: [&str; 2] = ["id", "key"];
/// Things that only hold a node's or link's details.
const HOLDERS: [&str; 4] = ["data", "attributes", "metadata", "properties"];
/// Details inside details are looked for this deep.
const MAX_DEPTH: usize = 4;

type Object = Map<String, Value>;

/// Read a network in JSON.
pub fn read(text: &str) -> Result<Import, String> {
    let root: Value = serde_json::from_str(text).map_err(|e| format!("it isn't JSON: {e}"))?;
    let mut all = Builder::default();
    let Some((graph, parts)) = find_graph(&root, &mut all) else {
        return Err(match root {
            Value::Array(_) => "it's a list, not a network with nodes and links".into(),
            _ => "there's no network in it: it needs a list of nodes and one of links".into(),
        });
    };
    // Without a word about it, links go from source to target, as in tables.
    let options = graph.and_then(|g| g.get("options"));
    let is_directed = match graph.and_then(|g| g.get("directed")) {
        Some(Value::Bool(directed)) => *directed,
        _ => options.and_then(|o| o.get("type")).and_then(Value::as_str) != Some("undirected"),
    };

    for (index, (own_id, node)) in parts.nodes.into_iter().enumerate() {
        let details = details(node);
        let named = first(&details, &ID).map(String::from);
        // Early D3 has no ids, and links count nodes from 0.
        let id = named.or(own_id).or(plain(node));
        let id = id.unwrap_or_else(|| index.to_string());
        let node = all.node(&id)?;
        for (name, text) in details {
            if !ID.contains(&name.as_str()) {
                let column = all.column(&name, &name);
                all.detail(node, column, &text);
            }
        }
    }
    for link in parts.links {
        let Value::Object(object) = link else {
            all.link(Link::default());
            continue;
        };
        let details = details(link);
        // D3 puts the whole node here once it has laid them out.
        let end = |names: &[&str]| {
            let inner = object.get("data").and_then(Value::as_object);
            let places = [Some(object), inner];
            let found = places
                .into_iter()
                .flatten()
                .find_map(|o| names.iter().find_map(|n| o.get(*n)));
            let id = |v: &Value| match v {
                Value::Object(node) => ["id", "key", "index"]
                    .iter()
                    .find_map(|k| node.get(*k).and_then(plain)),
                _ => plain(v),
            };
            found.and_then(id).unwrap_or_default()
        };
        let mut read = Link {
            ends: [end(&SOURCE), end(&TARGET)],
            strength: None,
            is_directed: match (object.get("directed"), object.get("undirected")) {
                (Some(Value::Bool(directed)), _) => *directed,
                (_, Some(Value::Bool(undirected))) => !undirected,
                _ => is_directed,
            },
        };
        for (name, text) in details {
            let is_known = |names: &[&str]| {
                names
                    .iter()
                    .any(|n| name == *n || name.starts_with(&format!("{n}.")))
            };
            if is_strength(&name) {
                read.strength = Some(text);
            } else if !is_known(&SOURCE)
                && !is_known(&TARGET)
                && !["id", "key", "index", "directed", "undirected"].contains(&name.as_str())
            {
                all.link_detail(&name);
            }
        }
        all.link(read);
    }
    all.finish()
}

/// The nodes, with an id if the file has that apart, and the links.
struct Parts<'a> {
    nodes: Vec<(Option<String>, &'a Value)>,
    links: Vec<&'a Value>,
}

/// Find the lists of nodes and links, and what they're in.
fn find_graph<'a>(root: &'a Value, all: &mut Builder) -> Option<(Option<&'a Object>, Parts<'a>)> {
    // Cytoscape can have nodes and links in one list.
    let mixed = |list: &'a [Value]| {
        let is_link = |v: &&Value| {
            let data = v.get("data").unwrap_or(v);
            v.get("group").and_then(Value::as_str) == Some("edges")
                || (data.get("source").is_some() && data.get("target").is_some())
        };
        let has_data = !list.is_empty() && list.iter().all(|v| v.get("data").is_some());
        let (links, nodes) = list.iter().partition::<Vec<_>, _>(is_link);
        has_data.then(|| Parts {
            nodes: nodes.into_iter().map(|n| (None, n)).collect(),
            links,
        })
    };
    let root = match root {
        Value::Object(root) => root,
        Value::Array(list) => return Some((None, mixed(list)?)),
        _ => return None,
    };
    let several = root.get("graphs").and_then(Value::as_array);
    if several.is_some_and(|g| g.len() > 1) {
        all.problems
            .add(|| "There are several networks in it. Only the first is read.".into());
    }
    let places = [
        Some(root),
        root.get("graph").and_then(Value::as_object),
        several.and_then(|g| g.first()?.as_object()),
        root.get("elements").and_then(Value::as_object),
    ];
    for place in places.into_iter().flatten() {
        let list = |names: &[&str]| names.iter().find_map(|n| place.get(*n));
        let links = list(&LINKS).and_then(Value::as_array);
        let nodes = match list(&NODES) {
            Some(Value::Array(nodes)) => Some(nodes.iter().map(|n| (None, n)).collect()),
            // Newer JSON Graph Format: nodes by their ids.
            Some(Value::Object(nodes)) => {
                Some(nodes.iter().map(|(id, n)| (Some(id.clone()), n)).collect())
            }
            _ => None,
        };
        if nodes.is_some() || links.is_some() {
            let parts = Parts {
                nodes: nodes.unwrap_or_default(),
                links: links.map(|l| l.iter().collect()).unwrap_or_default(),
            };
            // Cytoscape says things about the network beside its elements.
            let about = if place.contains_key("directed") {
                place
            } else {
                root
            };
            return Some((Some(about), parts));
        }
    }
    let elements = root.get("elements").and_then(Value::as_array)?;
    Some((Some(root), mixed(elements)?))
}

/// A word, number or yes and no as text. Nothing for lists, objects and nulls.
fn plain(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => Some(text.clone()),
        Value::Number(number) => Some(number.to_string()),
        Value::Bool(yes) => Some(yes.to_string()),
        _ => None,
    }
}

/// All of something's details, by name. Those inside others are called like
/// "address.city".
fn details(value: &Value) -> Vec<(String, String)> {
    fn add(found: &mut Vec<(String, String)>, before: &str, object: &Object, depth: usize) {
        // Beside what's known, Cytoscape writes what its window was doing with it.
        let is_cytoscape = depth == 0 && object.get("data").is_some_and(Value::is_object);
        for (name, value) in object {
            if is_cytoscape && !["data", "position"].contains(&name.as_str()) {
                continue;
            }
            match value {
                Value::Object(inner) if depth < MAX_DEPTH => {
                    let is_holder = before.is_empty() && HOLDERS.contains(&name.as_str());
                    let before = match is_holder {
                        true => String::new(),
                        false => format!("{before}{name}."),
                    };
                    add(found, &before, inner, depth + 1);
                }
                Value::Array(list) => {
                    let words: Vec<String> = list.iter().filter_map(plain).collect();
                    if !words.is_empty() {
                        found.push((format!("{before}{name}"), words.join(", ")));
                    }
                }
                _ => found.extend(plain(value).map(|text| (format!("{before}{name}"), text))),
            }
        }
    }
    let mut found = Vec::new();
    if let Value::Object(object) = value {
        add(&mut found, "", object, 0);
    }
    found
}

/// The first detail there is of these.
fn first<'a>(details: &'a [(String, String)], names: &[&str]) -> Option<&'a str> {
    let named = |name: &&str| details.iter().find(|(n, _)| n == name);
    names.iter().find_map(named).map(|(_, text)| text.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The same three people and two links, the way each program writes them.
    #[test]
    fn reads_every_form() {
        let forms = [
            (
                "D3",
                r#"{"nodes":[{"id":"a","age":4},{"id":"b"},{"id":"c"}],
                "links":[{"source":"a","target":"b","value":2},{"source":{"id":"b","x":1},"target":"c"}]}"#,
            ),
            (
                "early D3",
                r#"{"nodes":[{"name":"a","age":4},{"name":"b"},{"name":"c"}],
                "links":[{"source":0,"target":1,"value":2},{"source":1,"target":2}]}"#,
            ),
            (
                "NetworkX",
                r#"{"directed":true,"multigraph":false,"graph":{"name":"x"},
                "nodes":[{"age":4,"id":"a"},{"id":"b"},{"id":"c"}],
                "edges":[{"weight":2,"source":"a","target":"b"},{"source":"b","target":"c"}]}"#,
            ),
            (
                "Cytoscape",
                r#"{"data":{},"elements":{"nodes":[{"data":{"id":"a","age":4}},
                {"data":{"id":"b"},"selected":true},{"data":{"id":"c"}}],"edges":[
                {"data":{"source":"a","target":"b","weight":2},"grabbable":true},
                {"data":{"source":"b","target":"c"}}]}}"#,
            ),
            (
                "Cytoscape, one list",
                r#"[{"data":{"id":"a","age":4}},{"data":{"id":"b"}},{"data":{"id":"c"}},
                {"data":{"id":"e","source":"a","target":"b","weight":2}},
                {"data":{"id":"f","source":"b","target":"c"}}]"#,
            ),
            (
                "vis.js",
                r#"{"nodes":[{"id":1,"label":"a","age":4},{"id":2,"label":"b"},{"id":3,"label":"c"}],
                "edges":[{"from":1,"to":2,"value":2},{"from":2,"to":3}]}"#,
            ),
            (
                "graphology",
                r#"{"options":{"type":"directed"},"nodes":[{"key":"a","attributes":{"age":4}},
                {"key":"b"},{"key":"c"}],"edges":[{"key":"e","source":"a","target":"b",
                "attributes":{"weight":2}},{"key":"f","source":"b","target":"c"}]}"#,
            ),
            (
                "JSON Graph Format",
                r#"{"graph":{"directed":true,"nodes":{"a":{"metadata":{"age":4}},"b":{},"c":{}},
                "edges":[{"source":"a","target":"b","metadata":{"weight":2}},{"source":"b","target":"c"}]}}"#,
            ),
        ];
        for (form, text) in forms {
            let import = read(text).unwrap_or_else(|e| panic!("{form}: {e}"));
            let n = import.network;
            assert_eq!(n.names, ["a", "b", "c"], "{form}");
            assert_eq!(n.graph.links(), [[0, 1], [1, 2]], "{form}");
            assert_eq!(n.strength, [2.0, 1.0], "{form}");
            assert!(import.is_directed, "{form}");
            let age = n.columns.iter().find(|c| c.name == "age").unwrap();
            assert_eq!(age.values.show(0), "4", "{form}");
            assert_eq!(import.problems.count, 0, "{form}: {:?}", import.problems);
        }
    }

    #[test]
    fn keeps_details_inside_others() {
        let text = r#"{"nodes":[{"id":"a","at":{"city":"Leeds","tags":["x",1,null]},"no":null}],
            "links":[["a","a"],{"source":"a","target":"z"},{"source":"a","target":"a","kind":"k"}],
            "directed":false}"#;
        let import = read(text).unwrap();
        let columns: Vec<(&str, String)> = (import.network.columns.iter())
            .map(|c| (c.name.as_str(), c.values.show(0)))
            .collect();
        assert_eq!(
            columns,
            [("at.city", "Leeds".into()), ("at.tags", "x, 1".into())]
        );
        assert!(!import.is_directed);
        assert_eq!(import.network.graph.links().len(), 1);
        assert_eq!(import.problems.count, 3, "{:?}", import.problems);
    }

    #[test]
    fn explains_useless_files() {
        for (bad, why) in [
            ("{", "isn't JSON"),
            ("[1,2]", "a list"),
            (r#"{"name":"x","version":"1"}"#, "no network"),
            (r#"{"nodes":[],"links":[]}"#, "no nodes"),
        ] {
            let error = read(bad).unwrap_err();
            assert!(error.contains(why), "{error}");
        }
        // Links alone will do.
        let import = read(r#"{"links":[{"source":"a","target":"b"}]}"#).unwrap();
        assert_eq!(import.network.names, ["a", "b"]);
    }
}
