//! Puts a repository together as a network of its files, version by version.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;

use da_core::history::{LinkSpan, Recorder, Span, Version};
use da_core::{Column, Graph, History, Network, Repository, Values, repository, time};
use rayon::prelude::*;

use crate::imports::{Contents, look};
use crate::resolve::{Resolver, folder_of};
use crate::{Change, Commit, File, Source};

/// Commits with more files than this say nothing about which belong together:
/// they're moves, new formatting, or changes to every copyright line.
pub const MAX_TOGETHER: usize = 30;
/// Files have to change together this often to be linked.
pub const MIN_TOGETHER: u32 = 3;
/// And in at least one of this many changes to the one that changes most. Without
/// this, a list of changes would be linked to everything.
const RARELY: u32 = 10;
/// Most files in all versions added up. Repositories with many files get fewer
/// versions.
const MAX_ROWS: usize = 4_000_000;
/// How much is read before looking through it, in bytes.
const BATCH: usize = 64 << 20;

/// Files that aren't text, by their endings, so there's no need to read them.
const NOT_TEXT: [&str; 50] = [
    "png", "jpg", "jpeg", "gif", "bmp", "ico", "icns", "webp", "tif", "tiff", "psd", "pdf", "doc",
    "docx", "xls", "xlsx", "ppt", "pptx", "zip", "gz", "tgz", "bz2", "xz", "7z", "rar", "jar",
    "war", "class", "exe", "dll", "so", "dylib", "a", "o", "obj", "lib", "pdb", "bin", "dat",
    "ttf", "otf", "woff", "woff2", "eot", "mp3", "mp4", "wav", "ogg", "mov", "wasm",
];

/// A repository as a network.
#[derive(Clone, Debug)]
pub struct Found {
    /// Its files over time, linked by their imports.
    pub history: History,
    /// Its commits, and both kinds of links.
    pub repository: Repository,
    /// What someone should know about how it was read.
    pub notes: Vec<String>,
}

/// Read the files in a folder: as they are on the disk, or with their history.
pub fn read(path: &Path, with_history: bool) -> Result<Found, String> {
    let mut source = crate::open(path, with_history)?;
    let commits = source.commits()?;
    assemble(&mut *source, &commits)
}

/// Keeps track of files while they move.
///
/// A file stays the same node when it gets another name, and is called by its
/// latest.
#[derive(Default)]
struct Tracker {
    /// Which file each path is now.
    now: HashMap<String, usize>,
    /// Which file each path was, for those that moved away. Work that began before
    /// a move can still use the old name afterwards.
    before: HashMap<String, usize>,
    files: Vec<Tracked>,
}

/// What's known about a file so far.
#[derive(Clone, Default)]
struct Tracked {
    path: String,
    changes: u32,
    /// How many of the changes each person made.
    authors: BTreeMap<u32, u32>,
    /// When it was changed first and last, and by whom last.
    created: Option<i64>,
    changed: Option<i64>,
    changed_by: Option<u32>,
}

impl Tracked {
    /// Who changed it most often. Of several, whoever was in the repository first.
    fn main_author(&self) -> Option<u32> {
        let most = self.authors.iter().rev().max_by_key(|(_, count)| **count);
        most.map(|(person, _)| *person)
    }
}

impl Tracker {
    /// The file with a path, new if there's none.
    fn file(&mut self, path: &str, is_new: bool) -> usize {
        if let Some(&id) = self.now.get(path) {
            return id;
        }
        if let Some(&id) = self.before.get(path).filter(|_| !is_new) {
            return id;
        }
        self.add(path)
    }

    fn add(&mut self, path: &str) -> usize {
        self.files.push(Tracked {
            path: path.into(),
            ..Tracked::default()
        });
        let id = self.files.len() - 1;
        self.now.insert(path.into(), id);
        id
    }

    fn rename(&mut self, from: &str, to: &str) {
        if let Some(id) = self.now.remove(from) {
            self.before.insert(from.into(), id);
            self.now.insert(to.into(), id);
            self.files[id].path = to.into();
        }
    }

    /// Take in a change, and give the file it was to. `None` for folders.
    fn change(&mut self, change: &Change) -> Option<usize> {
        if let Some(from) = &change.from {
            if change.is_folder {
                let inside =
                    |p: &&String| p.strip_prefix(&**from).is_some_and(|r| r.starts_with('/'));
                let mut moved: Vec<String> = self.now.keys().filter(inside).cloned().collect();
                moved.sort_unstable();
                for old in moved {
                    self.rename(&old, &format!("{}{}", change.path, &old[from.len()..]));
                }
                return None;
            }
            self.rename(from, &change.path);
        }
        if change.is_folder {
            return None;
        }
        Some(self.file(&change.path, change.is_new))
    }
}

/// The files of one version, and what was known about each by then.
struct Moment {
    files: Vec<File>,
    states: Vec<State>,
}

/// A file at the end of a version.
struct State {
    /// Its number in the tracker.
    id: usize,
    changes: u32,
    people: usize,
    created: Option<i64>,
    changed: Option<i64>,
    /// Who changed it most, and who last.
    main_author: Option<u32>,
    changed_by: Option<u32>,
}

/// How long one version lasts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Day,
    Week,
    Months(i64),
}

impl Step {
    const ALL: [Self; 6] = [
        Self::Day,
        Self::Week,
        Self::Months(1),
        Self::Months(3),
        Self::Months(12),
        Self::Months(60),
    ];

    /// When the version ends that a time is in: the first second after it.
    fn end(self, at: i64) -> i64 {
        const DAY: i64 = 86_400;
        match self {
            Self::Day => (at.div_euclid(DAY) + 1) * DAY,
            // 1970 started on a Thursday; weeks here start on Mondays.
            Self::Week => ((at.div_euclid(DAY) + 3).div_euclid(7) * 7 + 4) * DAY,
            Self::Months(count) => {
                let (year, month) = time::year_and_month(at);
                let next = ((year * 12 + month - 1).div_euclid(count) + 1) * count;
                time::start_of_month(next.div_euclid(12), next.rem_euclid(12) + 1)
            }
        }
    }

    /// What to call the version that ends then.
    fn name(self, end: i64) -> String {
        let date = time::format(end - 86_400);
        match self {
            Self::Day | Self::Week => date,
            Self::Months(_) => date[..date.len() - 3].into(),
        }
    }
}

/// When each version ends, for commits at these times. As short as possible with at
/// most `most` of them.
fn steps(times: &[i64], most: usize) -> (Step, Vec<i64>) {
    let ends = |step: Step| -> Vec<i64> {
        let mut ends: Vec<i64> = times.iter().map(|t| step.end(*t)).collect();
        ends.sort_unstable();
        ends.dedup();
        ends
    };
    let all = Step::ALL.map(|step| (step, ends(step)));
    let fits = all.iter().find(|(_, ends)| ends.len() <= most);
    fits.unwrap_or(&all[Step::ALL.len() - 1]).clone()
}

/// What kind of file it is, by its ending.
fn kind_of(path: &str) -> String {
    let name = path.rsplit('/').next().unwrap_or(path);
    match name.rsplit_once('.') {
        Some((before, ending)) if !before.is_empty() && ending.len() <= 12 => ending.to_lowercase(),
        _ => name.into(),
    }
}

/// Split files into a handful of areas: folders that each hold a fair share.
///
/// The top folders alone say little where everything's in `src`, so the largest
/// folder is split until none has too much.
fn areas(paths: &[String]) -> Vec<String> {
    // More than there are colours, since many are tiny.
    const MOST: usize = 48;
    let mut areas: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    areas.insert(String::new(), (0..paths.len()).collect());
    // Those whose files are all right in them.
    let mut done: HashSet<String> = HashSet::new();
    loop {
        let open = areas.iter().filter(|(name, _)| !done.contains(*name));
        // Rust: `max_by_key` takes the last of equals, and `rev` makes that the first.
        let Some((name, files)) = open.rev().max_by_key(|(_, files)| files.len()) else {
            break;
        };
        // An eighth is little enough. The top is always split.
        if !name.is_empty() && files.len() * 8 <= paths.len() {
            break;
        }
        let (name, files) = (name.clone(), files.clone());
        let start = if name.is_empty() { 0 } else { name.len() + 1 };
        let mut inside: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        for file in files {
            let below = paths[file][start..].split_once('/');
            let own = below.map_or(name.clone(), |(f, _)| paths[file][..start + f.len()].into());
            inside.entry(own).or_default().push(file);
        }
        let is_whole = inside.keys().all(|k| *k == name);
        if is_whole || (!name.is_empty() && areas.len() - 1 + inside.len() > MOST) {
            done.insert(name);
            continue;
        }
        areas.remove(&name);
        if inside.contains_key(&name) {
            done.insert(name);
        }
        areas.extend(inside);
    }
    let mut result = vec![String::new(); paths.len()];
    for (name, files) in areas {
        let name = if name.is_empty() { "(top)" } else { &name };
        files.iter().for_each(|&f| result[f] = name.into());
    }
    result
}

/// Whether a file could be text, going by its ending.
pub(crate) fn is_text(path: &str) -> bool {
    !NOT_TEXT.contains(&&*kind_of(path))
}

/// Read the contents of files that aren't known yet.
fn learn(
    source: &mut dyn Source,
    time: Option<i64>,
    files: &[File],
    known: &mut HashMap<String, Contents>,
) -> Result<(), String> {
    let mut asked = HashSet::new();
    let new = files
        .iter()
        .filter(|f| is_text(&f.path))
        .filter(|f| !known.contains_key(&f.content));
    let new: Vec<File> = new.filter(|f| asked.insert(&f.content)).cloned().collect();
    let mut waiting: Vec<(usize, Vec<u8>)> = Vec::new();
    let mut size = 0;
    let mut look_through = |waiting: &mut Vec<(usize, Vec<u8>)>| {
        let found = waiting.par_drain(..).map(|(i, bytes)| {
            let file: &File = &new[i];
            (file.content.clone(), look(&file.path, &bytes))
        });
        known.par_extend(found);
    };
    source.contents(time, &new, &mut |i, bytes| {
        size += bytes.len();
        waiting.push((i, bytes));
        if size > BATCH {
            look_through(&mut waiting);
            size = 0;
        }
    })?;
    look_through(&mut waiting);
    // What can't be read needn't be tried again for every version.
    for file in new {
        known.entry(file.content).or_default();
    }
    Ok(())
}

/// Two files changing together: how often in all, and by each version it rose.
#[derive(Default)]
struct Pair {
    count: u32,
    rises: Vec<(u32, u32)>,
}

/// What the disk knows about files, leaving out what it doesn't know of any.
fn on_disk(files: &[File]) -> Vec<Column> {
    let disk = || files.iter().map(|f| f.disk.as_ref());
    let created: Vec<_> = disk().map(|d| d?.created).collect();
    let saved: Vec<_> = disk().map(|d| d?.saved).collect();
    let owner = disk().map(|d| d.and_then(|d| d.owner.clone()).unwrap_or_default());
    let owner: Vec<String> = owner.collect();
    let permissions = disk().map(|d| d.map_or(String::new(), |d| d.permissions.clone()));
    let mut columns = Vec::new();
    let mut add = |name: &str, is_known: bool, values| {
        if is_known {
            let name = name.into();
            columns.push(Column { name, values });
        }
    };
    let is_known = |times: &[Option<i64>]| times.iter().any(Option::is_some);
    add("created", is_known(&created), Values::Time(created));
    add("last saved", is_known(&saved), Values::Time(saved));
    let has_owners = owner.iter().any(|o| !o.is_empty());
    add("owner", has_owners, Values::Text(owner.into()));
    add("permissions", true, Values::Text(permissions.collect()));
    columns
}

fn assemble(source: &mut dyn Source, commits: &[Commit]) -> Result<Found, String> {
    let latest = source.files(None)?;
    if latest.is_empty() {
        return Err("there are no files in it".into());
    }
    let most = (MAX_ROWS / latest.len()).clamp(2, source.most_versions());
    let mut times: Vec<i64> = commits.iter().map(|c| c.time).collect();
    let (step, mut ends) = steps(&times, most);
    times.sort_unstable();
    if ends.is_empty() {
        ends.push(i64::MAX);
    }

    // Follow every file through all commits, stopping at the end of each version.
    let mut tracker = Tracker::default();
    let mut people: HashMap<&str, u32> = HashMap::new();
    let mut together: HashMap<[usize; 2], Pair> = HashMap::new();
    let mut of_commit: Vec<Vec<usize>> = vec![Vec::new(); commits.len()];
    let mut order: Vec<usize> = (0..commits.len()).collect();
    // Rust: a stable sort, so commits of the same second stay in order.
    order.sort_by_key(|&i| commits[i].time);
    let mut waiting = order.into_iter().peekable();
    let mut versions: Vec<Moment> = Vec::new();
    for (now, &end) in ends.iter().enumerate() {
        while let Some(i) = waiting.next_if(|&i| commits[i].time < end) {
            let commit = &commits[i];
            let count = people.len() as u32;
            let person = *people.entry(&commit.author).or_insert(count);
            let mut files: Vec<usize> = Vec::new();
            for change in &commit.changes {
                files.extend(tracker.change(change));
            }
            files.sort_unstable();
            files.dedup();
            for &f in &files {
                let file = &mut tracker.files[f];
                file.changes += 1;
                *file.authors.entry(person).or_default() += 1;
                file.created.get_or_insert(commit.time);
                file.changed = Some(commit.time);
                file.changed_by = Some(person);
            }
            if files.len() <= MAX_TOGETHER {
                for (at, &a) in files.iter().enumerate() {
                    for &b in &files[at + 1..] {
                        let pair = together.entry([a, b]).or_default();
                        pair.count += 1;
                        match pair.rises.last_mut() {
                            Some((version, count)) if *version == now as u32 => *count += 1,
                            _ => pair.rises.push((now as u32, pair.count)),
                        }
                    }
                }
            }
            of_commit[i] = files;
        }
        let is_last = now + 1 == ends.len();
        let files = match is_last {
            true => latest.clone(),
            false => source.files(Some(end - 1))?,
        };
        let mut used = HashSet::new();
        let states = files.iter().map(|f| {
            let mut id = tracker.file(&f.path, false);
            // Its old name may be in use again.
            if !used.insert(id) {
                id = tracker.add(&f.path);
                used.insert(id);
            }
            let file = &tracker.files[id];
            State {
                id,
                changes: file.changes,
                people: file.authors.len(),
                created: file.created,
                changed: file.changed,
                main_author: file.main_author(),
                changed_by: file.changed_by,
            }
        });
        let states = states.collect();
        versions.push(Moment { files, states });
    }

    // Two files can end up with the same name, one after the other. The latest to
    // change keeps it.
    let mut by_age: Vec<usize> = (0..tracker.files.len()).collect();
    by_age.sort_by_key(|&f| std::cmp::Reverse(tracker.files[f].changed));
    let mut taken: HashMap<String, u32> = HashMap::new();
    let mut names = vec![String::new(); tracker.files.len()];
    let current: HashSet<usize> = tracker.now.values().copied().collect();
    by_age.sort_by_key(|f| !current.contains(f));
    for f in by_age {
        let path = &tracker.files[f].path;
        let count = taken.entry(path.clone()).or_default();
        *count += 1;
        names[f] = match count {
            1 => path.clone(),
            2 => format!("{path} (earlier)"),
            n => format!("{path} (earlier {})", *n - 1),
        };
    }
    let area = areas(&names);
    let mut by_number = vec![""; people.len()];
    for (name, number) in &people {
        by_number[*number as usize] = name;
    }
    let person = |number: Option<u32>| number.map_or("", |n| by_number[n as usize]).to_string();

    let mut known: HashMap<String, Contents> = HashMap::new();
    let mut recorder = Recorder::default();
    let mut notes = source.notes();
    let count = versions.len();
    for (now, Moment { files, states }) in versions.iter().enumerate() {
        let is_last = now + 1 == count;
        let has_contents = is_last || source.knows_past_contents();
        if has_contents {
            let time = (!is_last).then(|| ends[now] - 1);
            learn(source, time, files, &mut known)?;
        }
        let inside = |f: &File| known.get(&f.content).filter(|_| has_contents);
        let with_contents: Vec<_> = files.iter().map(|f| (&*f.path, inside(f))).collect();
        let resolver = Resolver::new(&with_contents);
        let of_file = |(i, (path, contents)): (usize, &(&str, Option<&Contents>))| {
            let imports = contents.iter().flat_map(|c| &c.imports);
            let mut to: Vec<u32> = imports
                .flat_map(|import| resolver.find(path, import))
                .collect();
            to.sort_unstable();
            to.dedup();
            to.into_iter().map(|to| [i as u32, to]).collect::<Vec<_>>()
        };
        let links = with_contents
            .par_iter()
            .enumerate()
            .flat_map_iter(of_file)
            .collect::<Vec<_>>();
        let column = |name: &str, values| Column {
            name: name.into(),
            values,
        };
        let ids = || states.iter().map(|s| s.id);
        let is_tracked = !commits.is_empty();
        let mut columns = vec![
            column(
                "area",
                Values::Text(ids().map(|f| area[f].clone()).collect()),
            ),
            column(
                "folder",
                Values::Text(
                    ids()
                        .map(|f| match folder_of(&names[f]) {
                            "" => "(top)".to_string(),
                            folder => folder.into(),
                        })
                        .collect(),
                ),
            ),
            column(
                "type",
                Values::Text(files.iter().map(|f| kind_of(&f.path)).collect()),
            ),
            column(
                "lines",
                Values::Number(
                    files
                        .iter()
                        .map(|f| inside(f).map(|c| f64::from(c.lines)).filter(|l| *l > 0.0))
                        .collect(),
                ),
            ),
        ];
        let size = |f: &File| f.size.or_else(|| inside(f)?.size);
        columns.push(column(
            "size",
            Values::Number(files.iter().map(|f| size(f).map(|s| s as f64)).collect()),
        ));
        if files.iter().any(|f| f.disk.is_some()) {
            columns.extend(on_disk(files));
        }
        if is_tracked {
            columns.extend([
                column(
                    "commits",
                    Values::Number(states.iter().map(|t| Some(f64::from(t.changes))).collect()),
                ),
                column(
                    "people",
                    Values::Number(states.iter().map(|t| Some(t.people as f64)).collect()),
                ),
                column(
                    "last changed",
                    Values::Time(states.iter().map(|t| t.changed).collect()),
                ),
                column(
                    "created",
                    Values::Time(states.iter().map(|t| t.created).collect()),
                ),
                column(
                    "main author",
                    Values::Text(states.iter().map(|t| person(t.main_author)).collect()),
                ),
                column(
                    "last author",
                    Values::Text(states.iter().map(|t| person(t.changed_by)).collect()),
                ),
            ]);
        }
        let network = Network {
            strength: vec![1.0; links.len()],
            graph: Graph::new(files.len() as u32, links).expect("links are between known files"),
            names: ids().map(|f| names[f].clone()).collect(),
            columns,
        };
        let version = match is_tracked {
            true => Version {
                name: step.name(ends[now]),
                // The latest commit in it.
                time: times[..times.partition_point(|t| *t < ends[now])]
                    .last()
                    .copied(),
            },
            false => Version {
                name: "now".into(),
                time: None,
            },
        };
        recorder.add(version, &network);
    }
    let history = recorder.finish();

    // From here on by the history's numbers. Files that came and went within one
    // version have none.
    let nodes = history.names.iter().enumerate();
    let nodes: HashMap<&str, u32> = nodes.map(|(i, n)| (n.as_str(), i as u32)).collect();
    let node: Vec<Option<u32>> = names.iter().map(|n| nodes.get(&**n).copied()).collect();
    let mut stays: Vec<Vec<Span>> = vec![Vec::new(); history.names.len()];
    history
        .nodes
        .iter()
        .for_each(|n| stays[n.node as usize].push(n.span));

    // Small repositories can't have changed anything often.
    let least = if commits.len() < 50 { 2 } else { MIN_TOGETHER };
    let mut links = Vec::new();
    for ([a, b], pair) in together {
        let busier = tracker.files[a].changes.max(tracker.files[b].changes);
        let (Some(a), Some(b)) = (node[a], node[b]) else {
            continue;
        };
        if pair.count < least || pair.count * RARELY < busier {
            continue;
        }
        for (i, &(first, count)) in pair.rises.iter().enumerate() {
            let last = pair
                .rises
                .get(i + 1)
                .map_or(history.versions.len() as u32, |r| r.0)
                - 1;
            if count < least {
                continue;
            }
            // Only while both are there.
            for s in &stays[a as usize] {
                for t in &stays[b as usize] {
                    let first = first.max(s.first).max(t.first);
                    let last = last.min(s.last).min(t.last);
                    if first <= last {
                        links.push(LinkSpan {
                            ends: [a.min(b), a.max(b)],
                            strength: count as f32,
                            span: Span { first, last },
                        });
                    }
                }
            }
        }
    }
    // They came in no particular order.
    links.sort_unstable_by_key(|l| (l.ends, l.span.first));

    let as_nodes = |(commit, files): (&Commit, Vec<usize>)| repository::Commit {
        time: commit.time,
        subject: commit.subject.chars().take(200).collect(),
        nodes: files.into_iter().filter_map(|f| node[f]).collect(),
    };
    let mut told: Vec<_> = commits.iter().zip(of_commit).map(as_nodes).collect();
    told.retain(|c| !c.nodes.is_empty());
    told.sort_by_key(|c| c.time);
    if ends.len() > 1 && matches!(step, Step::Months(3..)) {
        notes.push("It has a long history or many files, so versions are far apart.".into());
    }
    let repository = Repository {
        system: source.system().into(),
        imports: history.links.clone(),
        together: links,
        commits: told,
    };
    Ok(Found {
        history,
        repository,
        notes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_are_as_short_as_there_is_room_for() {
        let day = |text| time::parse(text, time::DateOrder::MonthFirst).unwrap();
        let times = ["2020-02-28", "2020-02-29", "2020-03-01", "2021-12-31 23:59"].map(day);
        let named = |most| {
            let (step, ends) = steps(&times, most);
            ends.iter().map(|&e| step.name(e)).collect::<Vec<_>>()
        };
        assert_eq!(
            named(9),
            ["2020-02-28", "2020-02-29", "2020-03-01", "2021-12-31"]
        );
        // Three weeks would do as well: they're named after their last day, a Sunday.
        assert_eq!(named(3), ["2020-03-01", "2022-01-02"]);
        assert_eq!(named(1), ["2024-12"]);
        assert!(steps(&[], 5).1.is_empty());
    }

    #[test]
    fn a_name_used_twice_is_two_files() {
        let change = |path: &str, from: Option<&str>, is_new| Change {
            path: path.into(),
            from: from.map(String::from),
            is_folder: false,
            is_new,
        };
        let mut t = Tracker::default();
        let a = t.change(&change("a", None, true)).unwrap();
        assert_eq!(t.change(&change("b", Some("a"), true)), Some(a));
        // Work that began before the move still uses the old name.
        assert_eq!(t.change(&change("a", None, false)), Some(a));
        // But this is another file.
        let other = t.change(&change("a", None, true)).unwrap();
        assert_ne!(other, a);
        assert_eq!(t.change(&change("a", None, false)), Some(other));
        assert_eq!((&*t.files[a].path, &*t.files[other].path), ("b", "a"));
    }

    #[test]
    fn large_folders_are_split_into_areas() {
        let mut paths = vec!["README".to_string(), "docs/a".into()];
        paths.extend((0..20).map(|n| format!("src/one/{n}")));
        paths.extend((0..20).map(|n| format!("src/two/{n}")));
        paths.push("src/main".into());
        let areas = areas(&paths);
        let of = |path: &str| areas[paths.iter().position(|p| p == path).unwrap()].as_str();
        let found = ["README", "docs/a", "src/one/3", "src/two/3", "src/main"].map(of);
        assert_eq!(found, ["(top)", "docs", "src/one", "src/two", "src"]);
    }
}
