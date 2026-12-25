//! What's known about a network of files besides the network: its commits, and
//! the two kinds of links there can be between files.

use crate::History;
use crate::history::LinkSpan;

/// What links files to each other.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Wires {
    /// One file imports, includes or uses the other.
    #[default]
    Imports,
    /// The same commits changed both.
    Together,
}

/// One commit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Commit {
    /// When it was, in seconds since the start of 1970.
    pub time: i64,
    /// The first line of what it says.
    pub subject: String,
    /// The files it changed.
    pub nodes: Vec<u32>,
}

/// A repository, beside the [`History`] of its files. That history has one of the
/// two kinds of links; both are here, to change between them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Repository {
    /// The version control system, such as `Git`. Empty for a plain folder.
    pub system: String,
    /// From the file that imports to what it imports.
    pub imports: Vec<LinkSpan>,
    /// Files changed together. The strength is how many times.
    pub together: Vec<LinkSpan>,
    /// Every commit that changed files, earliest first.
    pub commits: Vec<Commit>,
}

impl Repository {
    /// The links of one kind.
    pub fn wires(&self, wires: Wires) -> &[LinkSpan] {
        match wires {
            Wires::Imports => &self.imports,
            Wires::Together => &self.together,
        }
    }

    /// Check that it fits the history, for a repository from a file.
    pub fn check(&self, history: &History) -> Result<(), String> {
        for links in [&self.imports, &self.together] {
            let with_links = History {
                links: links.clone(),
                names: history.names.clone(),
                versions: history.versions.clone(),
                ..History::default()
            };
            with_links.check()?;
        }
        let count = history.names.len() as u32;
        let mut nodes = self.commits.iter().flat_map(|c| &c.nodes);
        match nodes.all(|&n| n < count) {
            true => Ok(()),
            false => Err("a commit names a file that doesn't exist".into()),
        }
    }
}
