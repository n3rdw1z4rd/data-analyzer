//! What's known about a repository's files, beyond their network.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use da_analysis::folders::{self, Folder};
use da_app::Extra;
use da_core::Repository;
use da_core::repository::{Commit, Wires};

/// Pairs that are listed, at most.
const MAX_PAIRS: usize = 100;

/// Two files that change together although neither imports the other.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hidden {
    /// The files.
    pub ends: [u32; 2],
    /// How many commits changed both.
    pub times: u32,
    /// The share of changes to the one that changes less that also changed the
    /// other.
    pub share: f32,
}

/// The files of a repository.
pub struct FileInfo {
    /// Commits, and both kinds of links. Shared, to save it in the background.
    pub repository: Arc<Repository>,
    /// Which links are shown now.
    pub wires: Wires,
    /// Every folder there ever was, with its place. The first is the top.
    pub folders: Vec<Folder>,
    /// How many files each folder has now, with those in folders in it.
    pub counts: Vec<u32>,
    /// The commits that changed each file, as places in the list of them.
    commits: Vec<Vec<u32>>,
}

impl FileInfo {
    /// Get ready to show files with these paths.
    pub fn new(repository: Repository, paths: &[String]) -> Self {
        let mut commits = vec![Vec::new(); paths.len()];
        for (i, commit) in (0u32..).zip(&repository.commits) {
            commit
                .nodes
                .iter()
                .for_each(|&n| commits[n as usize].push(i));
        }
        Self {
            repository: Arc::new(repository),
            wires: Wires::Imports,
            folders: folders::arrange(paths).0,
            counts: Vec::new(),
            commits,
        }
    }

    /// Count the files that are there in each folder.
    fn count(&mut self, absent: &[bool]) {
        let there = |f: &Folder| f.files.iter().filter(|&&n| !absent[n as usize]).count() as u32;
        self.counts = self.folders.iter().map(there).collect();
        // Folders come after those they're in, so go backwards to add them up.
        for i in (1..self.folders.len()).rev() {
            if let Some(parent) = self.folders[i].parent {
                self.counts[parent] += self.counts[i];
            }
        }
    }

    /// The commits that changed a file, latest first. With `other`, only those that
    /// changed both.
    pub fn commits(&self, file: u32, other: Option<u32>) -> Vec<&Commit> {
        let others: Option<HashSet<u32>> =
            other.map(|o| self.commits[o as usize].iter().copied().collect());
        let both = |i: &&u32| others.as_ref().is_none_or(|o| o.contains(i));
        let ids = self.commits[file as usize].iter().rev().filter(both);
        ids.map(|&i| &self.repository.commits[i as usize]).collect()
    }

    /// The files that change together with one, and how often, most often first.
    pub fn together_with(&self, file: u32, version: usize) -> Vec<(u32, u32)> {
        let links = self.repository.together.iter();
        let links = links.filter(|l| l.span.contains(version) && l.ends.contains(&file));
        let mut found: Vec<(u32, u32)> = links
            .map(|l| (l.ends[usize::from(l.ends[0] == file)], l.strength as u32))
            .collect();
        found.sort_by_key(|&(other, times)| (std::cmp::Reverse(times), other));
        found
    }

    /// Files that change together without one importing the other, those that nearly
    /// always do first.
    ///
    /// Only for files whose imports are known, or every list of changes and every
    /// picture would be in it.
    pub fn hidden(&self, version: usize, paths: &[String]) -> Vec<Hidden> {
        let there = |l: &&da_core::history::LinkSpan| l.span.contains(version);
        let imports = self.repository.imports.iter().filter(there);
        let imports: HashSet<[u32; 2]> = imports.map(|l| l.ends).collect();
        let mut knows: HashMap<u32, bool> = HashMap::new();
        let mut is_code = |file: u32| {
            *knows.entry(file).or_insert_with(|| {
                use da_repo::imports::{Language, language};
                language(&paths[file as usize]).is_some_and(|l| l != Language::Package)
            })
        };
        let mut found = Vec::new();
        for l in self.repository.together.iter().filter(there) {
            let [a, b] = l.ends;
            if imports.contains(&[a, b]) || imports.contains(&[b, a]) || !is_code(a) || !is_code(b)
            {
                continue;
            }
            let least = self.commits[a as usize]
                .len()
                .min(self.commits[b as usize].len());
            found.push(Hidden {
                ends: l.ends,
                times: l.strength as u32,
                share: (l.strength / least.max(1) as f32).min(1.0),
            });
        }
        // Few commits prove little, so more of them count for more.
        let weight = |h: &Hidden| h.share * (1.0 - 1.0 / (1.0 + h.times as f32 / 10.0));
        found.sort_by(|a, b| weight(b).total_cmp(&weight(a)).then(a.ends.cmp(&b.ends)));
        found.truncate(MAX_PAIRS);
        found
    }
}

impl Extra for FileInfo {
    fn version_shown(&mut self, absent: &[bool]) {
        self.count(absent);
    }

    fn has_direction(&self) -> bool {
        self.wires == Wires::Imports
    }

    fn repository(&self) -> &Arc<Repository> {
        &self.repository
    }

    fn save(&self, put: &mut dyn FnMut(&str, String)) {
        let wires = match self.wires {
            Wires::Imports => "imports",
            Wires::Together => "together",
        };
        put("wires", wires.into());
    }
}

#[cfg(test)]
mod tests {
    use da_core::history::{LinkSpan, Span};

    use super::*;

    #[test]
    fn finds_what_belongs_together_without_saying_so() {
        let paths = ["a/x.rs", "a/y.rs", "b/z.rs", "notes.md"].map(String::from);
        let link = |ends, strength| LinkSpan {
            ends,
            strength,
            span: Span { first: 0, last: 0 },
        };
        let commit = |time, nodes: &[u32]| Commit {
            time,
            subject: format!("c{time}"),
            nodes: nodes.to_vec(),
        };
        let mut files = FileInfo::new(
            Repository {
                system: "Git".into(),
                imports: vec![link([1, 0], 1.0)],
                together: vec![link([0, 1], 3.0), link([0, 2], 2.0), link([0, 3], 9.0)],
                commits: vec![
                    commit(1, &[0, 1, 2]),
                    commit(2, &[0, 2, 3]),
                    commit(3, &[2]),
                ],
            },
            &paths,
        );
        let hidden = files.hidden(0, &paths);
        assert_eq!(hidden.len(), 1, "{hidden:?}");
        assert_eq!(
            (hidden[0].ends, hidden[0].times, hidden[0].share),
            ([0, 2], 2, 1.0)
        );
        assert_eq!(files.together_with(0, 0), [(3, 9), (1, 3), (2, 2)]);
        let subjects = |file, other| -> Vec<&str> {
            let commits = files.commits(file, other);
            commits.into_iter().map(|c| c.subject.as_str()).collect()
        };
        assert_eq!(subjects(2, None), ["c3", "c2", "c1"]);
        assert_eq!(subjects(2, Some(0)), ["c2", "c1"]);
        files.count(&[false, true, false, false]);
        let named = |path: &str| files.folders.iter().position(|f| f.path == path).unwrap();
        assert_eq!([files.counts[0], files.counts[named("a")]], [3, 1]);
    }
}
