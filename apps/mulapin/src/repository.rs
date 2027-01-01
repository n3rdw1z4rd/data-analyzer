//! What the app knows about a repository's files, beyond their network.

use std::cmp::Reverse;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;

use da_analysis::filter::Step;
use da_analysis::folders::{self, Folder};
use da_analysis::linking::Linker;
use da_core::repository::Commit;
use da_core::{Repository, language};
use da_repo::Control;

/// Pairs that are listed, at most.
const MAX_PAIRS: usize = 100;
/// Languages that get a tool each when a folder is opened, at most.
const MOST_LANGUAGES: usize = 4;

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
    /// The folder they're in, if it's known.
    pub source: Option<PathBuf>,
    /// The version control that folder is under, whether or not its history was read.
    pub control: Option<Control>,
    /// What the languages are called that files are in, in alphabetical order.
    pub languages: Vec<&'static str>,
    /// Commits, and both kinds of links. Shared, to save it in the background.
    pub repository: Arc<Repository>,
    /// Every folder there ever was, with its place. The first is the top.
    pub folders: Vec<Folder>,
    /// How many files each folder has now, with those in folders in it.
    pub counts: Vec<u32>,
    /// The commits that changed each file, as places in the list of them.
    commits: Vec<Vec<u32>>,
    /// The folder that each file is right in.
    folder_of: Vec<usize>,
}

/// What a folder is linked to: another folder as a whole, or a file that shares a
/// folder with it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Other {
    /// The largest folder that doesn't have this one in it.
    Folder(usize),
    /// A file.
    File(u32),
}

/// A folder as one thing: the files in it, and the links that lead out of it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Container {
    /// Which folder.
    pub folder: usize,
    /// The files that are there now, with those in folders in it.
    pub files: Vec<u32>,
    /// For each file of the repository, whether it's one of those.
    pub inside: Vec<bool>,
    /// Links with one end inside.
    pub crossing: Vec<[u32; 2]>,
    /// How many links have both ends inside.
    pub within: usize,
    /// Where links lead from here, and how many, most first.
    pub to: Vec<(Other, u32)>,
    /// Where links come from.
    pub from: Vec<(Other, u32)>,
    /// The commits that changed something in it, as places in the list of them,
    /// latest first.
    pub commits: Vec<u32>,
}

impl Container {
    /// Whether a file is in it, and there.
    pub fn has(&self, file: u32) -> bool {
        self.inside.get(file as usize).copied().unwrap_or(false)
    }
}

/// The version control that a repository was read from, when its folder isn't known.
fn known_by(repository: &Repository) -> Option<Control> {
    let mut systems = da_repo::SYSTEMS.into_iter();
    let system = systems.find(|name| *name == repository.system)?;
    let is_bare = false;
    Some(Control { system, is_bare })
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
        let folders = folders::arrange(paths).0;
        let mut folder_of = vec![0; paths.len()];
        for (i, folder) in folders.iter().enumerate() {
            folder.files.iter().for_each(|&f| folder_of[f as usize] = i);
        }
        let mut languages: Vec<_> = paths.iter().filter_map(|p| language::name_of(p)).collect();
        languages.sort_unstable();
        languages.dedup();
        Self {
            source: None,
            control: known_by(&repository),
            languages,
            repository: Arc::new(repository),
            folders,
            counts: Vec::new(),
            commits,
            folder_of,
        }
    }

    /// Say which folder they're in.
    pub fn set_source(&mut self, source: Option<PathBuf>) {
        let control = source.as_deref().and_then(da_repo::control);
        self.control = control.or(known_by(&self.repository));
        self.source = source;
    }

    /// Where a file with this path is on the disk now. Only ones in the folder count, since
    /// a project from somebody else may have any path in it.
    pub fn on_disk(&self, path: &str) -> Result<PathBuf, String> {
        let folder = self.source.as_ref();
        let folder = folder.ok_or("Which folder these files are in isn't known")?;
        let cant = |e: std::io::Error| format!("Can't open {path}: {e}");
        // Rust: collecting the parts again gives Windows its own kind of slashes.
        let file: PathBuf = folder.join(path).components().collect();
        // Rust: this follows links and "..", so what comes out is where it really is. On
        // Windows it's written in a way that many apps don't understand, so it's not opened.
        let real = file.canonicalize().map_err(cant)?;
        if !real.starts_with(folder.canonicalize().map_err(cant)?) || !real.is_file() {
            return Err(format!("{path} isn't a file in {}", folder.display()));
        }
        Ok(file)
    }

    /// The system whose history was read. `None` if that's only the files on the disk.
    pub fn system(&self) -> Option<&str> {
        Some(self.repository.system.as_str()).filter(|system| !system.is_empty())
    }

    /// Tools that make sense for these files: their history, and each language.
    pub fn offers(&self) -> Vec<Step> {
        let history = self.control.map(|c| Step::History(c.system.into()));
        let languages = self.languages.iter();
        let languages = languages.map(|name| Step::Link(Linker::Code(name.to_string())));
        history.into_iter().chain(languages).collect()
    }

    /// Tools that link the files, to begin with: one for each language that links any, the
    /// one with most first. Many languages share one tool.
    pub fn linkers(&self, paths: &[String]) -> Vec<Linker> {
        let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
        for link in &self.repository.imports {
            if let Some(name) = language::name_of(&paths[link.ends[0] as usize]) {
                *counts.entry(name).or_default() += 1;
            }
        }
        if counts.is_empty() || counts.len() > MOST_LANGUAGES {
            return vec![Linker::Imports];
        }
        let mut counts: Vec<(&str, usize)> = counts.into_iter().collect();
        // Rust: this keeps the order of equals.
        counts.sort_by_key(|&(_, count)| Reverse(count));
        let names = counts.into_iter();
        names.map(|(name, _)| Linker::Code(name.into())).collect()
    }

    /// For each folder, how many files in it `is_it`, with those in folders in it.
    pub fn count_in_folders(&self, is_it: impl Fn(u32) -> bool) -> Vec<u32> {
        let own = |f: &Folder| f.files.iter().filter(|&&n| is_it(n)).count() as u32;
        let mut counts: Vec<u32> = self.folders.iter().map(own).collect();
        // Folders come after those they're in, so go backwards to add them up.
        for i in (1..self.folders.len()).rev() {
            if let Some(parent) = self.folders[i].parent {
                counts[parent] += counts[i];
            }
        }
        counts
    }

    /// The folder with this path.
    pub fn folder_named(&self, path: &str) -> Option<usize> {
        self.folders.iter().position(|f| f.path == path)
    }

    /// Whether a folder is another one or somewhere in it.
    fn is_within(&self, mut folder: usize, outer: usize) -> bool {
        // Those further in always come later.
        while folder > outer {
            let Some(parent) = self.folders[folder].parent else {
                break;
            };
            folder = parent;
        }
        folder == outer
    }

    /// What a folder has in it, and what that's linked to by `links`.
    pub fn container(&self, folder: usize, absent: &[bool], links: &[[u32; 2]]) -> Container {
        let mut inside = vec![false; self.folder_of.len()];
        let mut files = Vec::new();
        for (file, &own) in (0u32..).zip(&self.folder_of) {
            if !absent[file as usize] && self.is_within(own, folder) {
                inside[file as usize] = true;
                files.push(file);
            }
        }
        // As far up as folders go without having this one in them too.
        let other = |file: u32| {
            let mut at = self.folder_of[file as usize];
            if self.is_within(folder, at) {
                return Other::File(file);
            }
            while let Some(parent) = self.folders[at].parent {
                if self.is_within(folder, parent) {
                    break;
                }
                at = parent;
            }
            Other::Folder(at)
        };
        let (mut to, mut from) = (HashMap::new(), HashMap::new());
        let (mut crossing, mut within) = (Vec::new(), 0);
        for &[a, b] in links {
            match (inside[a as usize], inside[b as usize]) {
                (true, true) => within += 1,
                (true, false) => *to.entry(other(b)).or_insert(0) += 1,
                (false, true) => *from.entry(other(a)).or_insert(0) += 1,
                (false, false) => {}
            }
            if inside[a as usize] != inside[b as usize] {
                crossing.push([a, b]);
            }
        }
        // Sorted, because a HashMap's own order changes from run to run.
        let sorted = |counts: HashMap<Other, u32>| {
            let mut counts: Vec<(Other, u32)> = counts.into_iter().collect();
            counts.sort_unstable_by_key(|&(other, count)| (Reverse(count), other));
            counts
        };
        let commits = files.iter().flat_map(|&f| &self.commits[f as usize]);
        let mut commits: Vec<u32> = commits.copied().collect();
        commits.sort_unstable_by(|a, b| b.cmp(a));
        commits.dedup();
        Container {
            folder,
            files,
            inside,
            crossing,
            within,
            to: sorted(to),
            from: sorted(from),
            commits,
        }
    }

    /// Count the files that are there in each folder.
    pub fn count(&mut self, absent: &[bool]) {
        self.counts = self.count_in_folders(|n| !absent[n as usize]);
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
        found.sort_by_key(|&(other, times)| (Reverse(times), other));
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

#[cfg(test)]
mod tests {
    use da_core::history::{LinkSpan, Span};

    use super::*;

    #[test]
    fn only_files_in_the_folder_are_on_the_disk() {
        let top = std::env::temp_dir().join(format!("mulapin-on-disk-{}", std::process::id()));
        let folder = top.join("project");
        std::fs::create_dir_all(folder.join("src")).unwrap();
        std::fs::write(folder.join("src/a & b.rs"), "").unwrap();
        std::fs::write(top.join("secret.txt"), "").unwrap();
        let mut files = FileInfo::new(Repository::default(), &[]);
        assert!(files.on_disk("src/a & b.rs").is_err(), "no folder yet");
        files.set_source(Some(folder));
        assert!(files.on_disk("src/a & b.rs").unwrap().is_file());
        let outside = top.join("secret.txt").display().to_string();
        for path in ["src", "gone.rs", "../secret.txt", &outside] {
            assert!(files.on_disk(path).is_err(), "{path}");
        }
        std::fs::remove_dir_all(top).unwrap();
    }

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

    #[test]
    fn folders_have_links_of_their_own() {
        let paths = [
            "main.rs",
            "a/lib.rs",
            "a/x/one.rs",
            "a/x/deep/two.rs",
            "a/y/z/three.rs",
            "a-b/four.rs",
        ]
        .map(String::from);
        let commit = |nodes: &[u32]| Commit {
            time: 0,
            subject: String::new(),
            nodes: nodes.to_vec(),
        };
        let repository = Repository {
            system: "Git".into(),
            imports: vec![],
            together: vec![],
            commits: vec![commit(&[0]), commit(&[2, 3]), commit(&[3])],
        };
        let files = FileInfo::new(repository, &paths);
        let named = |path: &str| files.folder_named(path).unwrap();
        let links = [[2, 3], [2, 4], [3, 4], [3, 1], [0, 2], [5, 3], [0, 5]];
        let c = files.container(named("a/x"), &[false; 6], &links);
        assert_eq!(c.files, [2, 3]);
        assert_eq!((c.within, c.crossing.len()), (1, 5));
        // Everything in `a/y` counts as that. `lib.rs` is in the same folder as `a/x`.
        let y = Other::Folder(named("a/y"));
        assert_eq!(c.to, [(y, 2), (Other::File(1), 1)]);
        let from = [(Other::Folder(named("a-b")), 1), (Other::File(0), 1)];
        assert_eq!(c.from, from);
        assert_eq!(c.commits, [2, 1]);
        // Without a file that isn't there in this version.
        let absent = [false, false, true, false, false, false];
        assert_eq!(files.container(named("a/x"), &absent, &[[3, 4]]).files, [3]);
        // The top has everything in it.
        let top = files.container(0, &[false; 6], &links);
        assert_eq!((top.within, top.crossing.len()), (7, 0));
    }

    #[test]
    fn each_language_gets_a_tool_unless_there_are_many() {
        let paths = ["a.rs", "b.rs", "c.ts", "d.py", "e.go", "f.lua"].map(String::from);
        let link = |from| LinkSpan {
            ends: [from, 1],
            strength: 1.0,
            span: Span { first: 0, last: 0 },
        };
        let linkers = |from: &[u32]| {
            let imports = from.iter().map(|&n| link(n)).collect();
            let repository = Repository {
                imports,
                ..Repository::default()
            };
            FileInfo::new(repository, &paths).linkers(&paths)
        };
        let code = |name: &str| Linker::Code(name.into());
        assert_eq!(linkers(&[0, 2, 2]), [code("TypeScript"), code("Rust")]);
        assert_eq!(linkers(&[0, 2, 3, 4, 5]), [Linker::Imports]);
        assert_eq!(linkers(&[]), [Linker::Imports]);
    }
}
