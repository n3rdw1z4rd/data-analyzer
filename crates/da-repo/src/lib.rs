//! Reads a repository as a network: every file is a node, linked to the files it
//! imports and to those that changed in the same commits.
//!
//! - [`git`], [`hg`], [`svn`], [`cvs`] and [`folder`] each read one kind of
//!   repository, and give the same [`Source`].
//! - [`open`] finds out which it is, and [`control`] only looks.
//! - [`imports`] finds what a file imports, and [`resolve`] which files that means.
//! - [`network`] puts it together.
//! - [`search`] finds text in the files.
//!
//! Repositories come from anywhere, so nothing in them is trusted, and none of
//! their own settings may run anything.

mod aliases;
pub mod cvs;
pub mod folder;
pub mod git;
pub mod hg;
pub mod imports;
pub mod network;
pub mod resolve;
mod rust;
pub mod search;
pub mod svn;
#[cfg(test)]
mod tests;
mod within;

use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};

pub use network::{Found, read};

/// What one commit did to one file or folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    /// Its path within the repository, with `/` between the parts.
    pub path: String,
    /// What it was called before, if this moved it.
    pub from: Option<String>,
    /// Whether it's a folder, with everything in it. Only moves say so.
    pub is_folder: bool,
    /// Whether it wasn't there before, as far as the system says.
    pub is_new: bool,
}

/// One commit, as its system tells it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Commit {
    /// When it was, in seconds since the start of 1970.
    pub time: i64,
    /// Who made it, by name.
    pub author: String,
    /// The first line of what it says.
    pub subject: String,
    /// What it changed.
    pub changes: Vec<Change>,
}

/// A file at some moment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct File {
    /// Its path within the repository.
    pub path: String,
    /// Stands for what's in it: the same if that's the same.
    pub content: String,
    /// How large it is in bytes, if that's known without reading it.
    pub size: Option<u64>,
    /// What the disk says about it. Only for plain folders: in a working copy that's
    /// about when and by whom it was fetched.
    pub disk: Option<Disk>,
}

/// What a disk knows about a file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Disk {
    /// When it was put there, in seconds since the start of 1970. Not every disk
    /// knows.
    pub created: Option<i64>,
    /// When it was last written to.
    pub saved: Option<i64>,
    /// The user it belongs to, on systems other than Windows.
    pub owner: Option<String>,
    /// Who may do what with it, such as `rw-r--r--`.
    pub permissions: String,
}

/// A repository of any kind.
pub trait Source {
    /// What it's called: `Git`, for example. Empty for a plain folder.
    fn system(&self) -> &'static str;

    /// Every commit, earliest first.
    fn commits(&mut self) -> Result<Vec<Commit>, String>;

    /// The files there were at a moment, or are now.
    fn files(&mut self, time: Option<i64>) -> Result<Vec<File>, String>;

    /// What was in these files at that moment. Calls `see` with the place in
    /// `files` of each that can be read, so that they needn't all be in memory.
    fn contents(
        &mut self,
        time: Option<i64>,
        files: &[File],
        see: &mut dyn FnMut(usize, Vec<u8>),
    ) -> Result<(), String>;

    /// Most versions to look at. Fewer if each takes long.
    fn most_versions(&self) -> usize {
        240
    }

    /// Whether [`Source::contents`] works for the past, within reasonable time.
    fn knows_past_contents(&self) -> bool {
        true
    }

    /// What someone should know about how it was read.
    fn notes(&self) -> Vec<String> {
        Vec::new()
    }
}

/// Largest file that's looked into, in bytes. Larger ones aren't written by hand.
const MAX_LOOK: u64 = 2 << 20;

/// The systems whose history can be read.
pub const SYSTEMS: [&str; 4] = ["CVS", "Git", "Mercurial", "Subversion"];

/// The version control that a folder is under.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Control {
    /// One of [`SYSTEMS`].
    pub system: &'static str,
    /// There's only the history, and no files to look at without it.
    pub is_bare: bool,
}

/// Where a history is.
enum Kept {
    Cvs,
    /// In a CVS repository that this is a working copy of.
    CvsElsewhere,
    Svn,
    /// This folder, or one that it's in, is a working copy.
    SvnCopy,
    BareGit,
    /// In this folder, which can be further up.
    Git(PathBuf),
    Hg(PathBuf),
}

fn look_for(path: &Path) -> Option<Kept> {
    if cvs::is_repository(path) {
        return Some(Kept::Cvs);
    }
    if svn::is_repository(path) {
        return Some(Kept::Svn);
    }
    // A Git repository without a working copy.
    if path.join("HEAD").is_file() && path.join("objects").is_dir() {
        return Some(Kept::BareGit);
    }
    // The closest one counts, for repositories in repositories.
    for folder in path.ancestors() {
        if folder.join(".git").exists() {
            return Some(Kept::Git(folder.into()));
        }
        if folder.join(".hg").is_dir() {
            return Some(Kept::Hg(folder.into()));
        }
        if folder.join(".svn").is_dir() {
            return Some(Kept::SvnCopy);
        }
    }
    (path.join("CVS").join("Root").is_file()).then_some(Kept::CvsElsewhere)
}

/// A folder's full path.
fn folder_at(path: &Path) -> Result<PathBuf, String> {
    let mut path = std::path::absolute(path).map_err(|e| e.to_string())?;
    if !path.is_dir() {
        return Err("that isn't a folder".into());
    }
    if path.components().any(|c| c == Component::ParentDir) {
        // Going by names alone, `a/../b` would be in `a`.
        path = path.canonicalize().map_err(|e| e.to_string())?;
    }
    Ok(path)
}

/// Which version control a folder is under, if any. This only looks for its traces.
pub fn control(path: &Path) -> Option<Control> {
    let (system, is_bare) = match look_for(&folder_at(path).ok()?)? {
        Kept::Cvs => ("CVS", true),
        Kept::CvsElsewhere => ("CVS", false),
        Kept::Svn => ("Subversion", true),
        Kept::SvnCopy => ("Subversion", false),
        Kept::BareGit => ("Git", true),
        Kept::Git(_) => ("Git", false),
        Kept::Hg(_) => ("Mercurial", false),
    };
    Some(Control { system, is_bare })
}

/// Open the files in a folder: as they are on the disk, or with their history. That's only
/// about this folder, even if the repository has more.
pub fn open(path: &Path, with_history: bool) -> Result<Box<dyn Source>, String> {
    let path = folder_at(path)?;
    if !with_history {
        return Ok(Box::new(folder::Folder::open(&path)));
    }
    let kept = look_for(&path).ok_or("it isn't under version control")?;
    Ok(match kept {
        Kept::Cvs => Box::new(cvs::Cvs::open(&path)?),
        Kept::CvsElsewhere => Box::new(cvs::Cvs::open_copy(&path)?),
        // It goes by the folder it's given.
        Kept::Svn | Kept::SvnCopy => Box::new(svn::Svn::open(&path)?),
        Kept::BareGit => Box::new(git::Git::open(&path)?),
        Kept::Git(top) => within::part_of(git::Git::open(&top)?, &top, &path),
        Kept::Hg(top) => within::part_of(hg::Hg::open(&top)?, &top, &path),
    })
}

/// Run a command and give what it prints.
fn output(command: &mut Command, name: &str) -> Result<Vec<u8>, String> {
    let output = command
        .stdin(Stdio::null())
        .output()
        .map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => {
                format!("{name} isn't installed, and it's needed to read this repository")
            }
            _ => format!("can't run {name}: {e}"),
        })?;
    if !output.status.success() {
        let why = String::from_utf8_lossy(&output.stderr);
        let why: Vec<&str> = why.trim().lines().take(5).collect();
        return Err(format!("{name} says: {}", why.join(" ")));
    }
    Ok(output.stdout)
}

/// Text that may not be in UTF-8, as old repositories often aren't.
fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// The first line of a message.
fn first_line(message: &str) -> String {
    message.trim().lines().next().unwrap_or("").to_string()
}

/// A place for files that are needed for a moment. It's removed afterwards.
struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Result<Self, String> {
        use std::sync::atomic::{AtomicU32, Ordering};
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let number = COUNT.fetch_add(1, Ordering::Relaxed);
        let name = format!("data-analyzer-{}-{number}", std::process::id());
        let folder = std::env::temp_dir().join(name);
        // Fails if it's there already, so it can't be somebody else's.
        std::fs::create_dir(&folder).map_err(|e| format!("can't make a temporary folder: {e}"))?;
        Ok(Self(folder))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The last of some times that's no later than `time`. They're nearly in order,
/// but clocks can be wrong.
fn latest(
    times: impl DoubleEndedIterator<Item = i64> + ExactSizeIterator,
    time: Option<i64>,
) -> Option<usize> {
    let Some(time) = time else {
        return times.len().checked_sub(1);
    };
    times
        .enumerate()
        .rev()
        .find(|(_, t)| *t <= time)
        .map(|(i, _)| i)
}
