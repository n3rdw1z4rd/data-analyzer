//! Reads the network of packages in a `Cargo.lock`. A link means "depends on".
//!
//! The file doesn't say whether a dependency is a normal, build or development
//! one, so neither does the network.

use std::collections::HashMap;

use da_core::{Column, Graph, Network, Values};
use serde::Deserialize;

use crate::{Import, Problems};

#[derive(Deserialize)]
struct LockFile {
    #[serde(default)]
    package: Vec<Package>,
    /// Before 2017, the project itself was apart from the packages it needs.
    root: Option<Package>,
}

#[derive(Deserialize)]
struct Package {
    name: String,
    version: String,
    source: Option<String>,
    #[serde(default)]
    dependencies: Vec<String>,
}

/// The part of a version that changes when compatibility breaks: `1` for 1.2.3,
/// `0.3` for 0.3.4 and `0.0.5` for 0.0.5.
fn compatible_line(version: &str) -> &str {
    let core = version.split(['-', '+']).next().unwrap_or(version);
    let mut parts = core.split('.');
    let mut end = 0;
    // Keep parts up to and including the first that isn't zero.
    for part in parts.by_ref() {
        end += part.len() + usize::from(end > 0);
        if part != "0" {
            break;
        }
    }
    &core[..end]
}

/// Where a package comes from, in one word.
fn origin(source: Option<&str>) -> &'static str {
    match source {
        // Cargo leaves the source out for packages on the same disk.
        None => "local",
        Some(s) if s.starts_with("git+") => "git",
        Some("registry+https://github.com/rust-lang/crates.io-index") => "crates.io",
        Some(_) => "other registry",
    }
}

/// Read a `Cargo.lock`.
///
/// Nodes are named by package and compatible version, like `serde 1`, so an
/// update from 1.0.1 to 1.0.2 is the same node with a new `version`.
pub fn read(text: &str) -> Result<Import, String> {
    let file: LockFile = toml::from_str(text).map_err(|e| format!("not a Cargo.lock: {e}"))?;
    let mut packages = file.package;
    packages.extend(file.root);
    if packages.is_empty() {
        return Err("there are no packages in this file".into());
    }

    let mut names: Vec<String> = packages
        .iter()
        .map(|p| format!("{} {}", p.name, compatible_line(&p.version)))
        .collect();
    make_unique(&mut names, &packages);

    // A dependency is written with just enough to be clear: "name", then
    // "name version", then "name version (source)". So look up all three.
    let mut by_label: HashMap<String, Vec<u32>> = HashMap::new();
    for (id, p) in (0u32..).zip(&packages) {
        let mut labels = vec![p.name.clone(), format!("{} {}", p.name, p.version)];
        if let Some(source) = &p.source {
            labels.push(format!("{} {} ({source})", p.name, p.version));
        }
        for label in labels {
            by_label.entry(label).or_default().push(id);
        }
    }

    let mut problems = Problems::default();
    let mut links = Vec::new();
    for (id, p) in (0u32..).zip(&packages) {
        for dependency in &p.dependencies {
            match by_label.get(dependency).map(Vec::as_slice) {
                Some(&[target]) => links.push([id, target]),
                Some(_) => problems.add(|| {
                    format!(
                        "{} depends on {dependency:?}, which could be several packages",
                        p.name
                    )
                }),
                None => problems.add(|| {
                    format!(
                        "{} depends on {dependency:?}, which isn't in the file",
                        p.name
                    )
                }),
            }
        }
    }

    let origins = packages
        .iter()
        .map(|p| origin(p.source.as_deref()).to_string());
    let columns = vec![
        Column {
            name: "source".into(),
            values: Values::Text(origins.collect()),
        },
        Column {
            name: "version".into(),
            values: Values::Text(packages.iter().map(|p| p.version.clone()).collect()),
        },
    ];
    let strength = vec![1.0; links.len()];
    let graph = Graph::new(packages.len() as u32, links).map_err(|e| e.to_string())?;
    let network = Network::new(graph, names, strength, columns)?;
    Ok(Import {
        network,
        problems,
        names_are: None,
        rows: None,
        tables: None,
        is_directed: true,
    })
}

/// Two packages can share a name and compatible version, if they come from
/// different places. Name those in full.
fn make_unique(names: &mut [String], packages: &[Package]) {
    let mut seen: HashMap<String, u32> = HashMap::new();
    for name in names.iter() {
        *seen.entry(name.clone()).or_default() += 1;
    }
    for (name, p) in names.iter_mut().zip(packages) {
        if seen[name] > 1 {
            let source = p.source.as_deref().unwrap_or("local");
            *name = format!("{} {} ({source})", p.name, p.version);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_files_have_the_project_apart() {
        let text = r#"
            [root]
            name = "app"
            version = "0.1.0"
            dependencies = ["libc 0.2.1 (registry+https://github.com/rust-lang/crates.io-index)"]
            [[package]]
            name = "libc"
            version = "0.2.1"
            source = "registry+https://github.com/rust-lang/crates.io-index"
        "#;
        let import = read(text).unwrap();
        assert_eq!(import.network.names, ["libc 0.2", "app 0.1"]);
        assert_eq!(import.network.graph.links(), [[1, 0]]);
        assert_eq!(import.problems.count, 0);
    }

    const SMALL: &str = r#"
version = 4

[[package]]
name = "app"
version = "0.1.0"
dependencies = ["rand 0.8.5", "rand 0.9.1", "serde", "missing"]

[[package]]
name = "rand"
version = "0.8.5"
source = "registry+https://github.com/rust-lang/crates.io-index"

[[package]]
name = "rand"
version = "0.9.1"
source = "git+https://example.com/rand#abc"
dependencies = ["serde"]

[[package]]
name = "serde"
version = "1.0.200"
source = "registry+https://github.com/rust-lang/crates.io-index"
"#;

    #[test]
    fn reads_packages_and_dependencies() {
        let Import {
            network, problems, ..
        } = read(SMALL).unwrap();
        assert_eq!(
            network.names,
            ["app 0.1", "rand 0.8", "rand 0.9", "serde 1"]
        );
        assert_eq!(network.graph.links(), [[0, 1], [0, 2], [0, 3], [2, 3]]);
        let shown = |c: usize, n| network.columns[c].values.show(n);
        assert_eq!(
            [shown(0, 0), shown(0, 1), shown(0, 2)],
            ["local", "crates.io", "git"]
        );
        assert_eq!(shown(1, 3), "1.0.200");
        assert_eq!(problems.count, 1);
        assert!(problems.messages[0].contains("\"missing\""));
    }

    #[test]
    fn finds_the_compatible_version() {
        let cases = [
            ("1.2.3", "1"),
            ("0.3.4", "0.3"),
            ("0.0.5", "0.0.5"),
            ("0.0.0", "0.0.0"),
            ("10.0.0-rc.1", "10"),
            ("1.1.3+spec-1.1.0", "1"),
            ("", ""),
        ];
        for (version, line) in cases {
            assert_eq!(compatible_line(version), line, "{version}");
        }
    }

    #[test]
    fn same_named_packages_stay_apart() {
        let text = r#"
[[package]]
name = "a"
version = "1.0.0"
[[package]]
name = "a"
version = "1.0.0"
source = "git+https://example.com/a"
[[package]]
name = "b"
version = "1.0.0"
dependencies = ["a 1.0.0 (git+https://example.com/a)", "a"]
"#;
        let Import {
            network, problems, ..
        } = read(text).unwrap();
        assert_ne!(network.names[0], network.names[1]);
        assert_eq!(network.graph.links(), [[2, 1]]);
        assert_eq!(problems.count, 1, "plain \"a\" could be either");
    }

    #[test]
    fn explains_other_files() {
        assert!(read("hello").is_err());
        assert!(read("[package]\nname = \"x\"").is_err());
        assert!(read("").is_err());
    }

    /// This repository's own file: real, and complete by definition.
    #[test]
    fn reads_a_real_file() {
        let text = include_str!("../../../Cargo.lock");
        let Import {
            network, problems, ..
        } = read(text).unwrap();
        assert_eq!(problems, Problems::default());
        assert_eq!(network.names.len(), text.matches("[[package]]").count());
        assert!(network.names.iter().any(|n| n == "da-core 0.1"));
        let mut names = network.names.clone();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), network.names.len(), "names are unique");
    }
}
