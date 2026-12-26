//! Mercurial, through its own program.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::{Change, Commit, File, MAX_LOOK, Scratch, Source, output, text};

/// Between two files that are printed one after the other. Files with a zero in
/// them aren't looked into anyway.
const END: &str = "\0<end of file>\0";

/// A Mercurial repository.
pub struct Hg {
    folder: PathBuf,
    /// Its commits and their times, earliest first.
    log: Vec<(String, i64)>,
    commits: Vec<Commit>,
}

impl Hg {
    /// Open the repository in a folder.
    pub fn open(folder: &Path) -> Result<Self, String> {
        let mut hg = Self {
            folder: folder.to_path_buf(),
            log: Vec::new(),
            commits: Vec::new(),
        };
        // What the working copy is based on, or the latest if there's none.
        let log = |from: &str| {
            let which = format!("::{from}");
            let form = "\\x01{node}\\0{date|hgdate}\\0{author|person}\\0{desc|firstline}\\0\
                        {file_copies % 'C\\0{source}\\0{name}\\0'}\
                        {file_dels % 'D\\0{file}\\0'}\
                        {file_adds % 'A\\0{file}\\0'}{file_mods % 'M\\0{file}\\0'}";
            hg.ask(&["log", "-r", &which, "-T", form])
        };
        let mut all = log(".")?;
        if all.is_empty() {
            all = log("tip")?;
        }
        if all.is_empty() {
            return Err("it has no commits yet".into());
        }
        let mut parts = all.split(|b| *b == 0).map(text);
        while let Some(part) = parts.next() {
            if let Some(hash) = part.strip_prefix('\u{1}') {
                // Seconds, then the time zone.
                let date = parts.next().unwrap_or_default();
                let time = date.split(['.', ' ']).next().and_then(|t| t.parse().ok());
                hg.log.push((hash.into(), time.unwrap_or(0)));
                hg.commits.push(Commit {
                    time: time.unwrap_or(0),
                    author: parts.next().unwrap_or_default(),
                    subject: parts.next().unwrap_or_default(),
                    changes: Vec::new(),
                });
                continue;
            }
            let (Some(commit), Some(name)) = (hg.commits.last_mut(), parts.next()) else {
                continue;
            };
            let copied_to = if part == "C" { parts.next() } else { None };
            commit.changes.push(match copied_to {
                Some(path) => Change {
                    path,
                    from: Some(name),
                    is_folder: false,
                    is_new: true,
                },
                None => Change {
                    path: name,
                    from: None,
                    is_folder: false,
                    is_new: part == "A",
                },
            });
        }
        for commit in &mut hg.commits {
            tidy(commit);
        }
        Ok(hg)
    }

    /// Mercurial, without the settings of the repository or of whoever runs it,
    /// since those can name programs to run.
    fn command(&self) -> Command {
        let mut hg = Command::new("hg");
        hg.env("HGPLAIN", "1")
            .env("HGRCPATH", "")
            .env("HGRCSKIPREPO", "1")
            .env("HGENCODING", "utf-8")
            .env("HGENCODINGMODE", "replace");
        hg.arg("--cwd").arg(&self.folder).arg("--noninteractive");
        hg
    }

    fn ask(&self, arguments: &[&str]) -> Result<Vec<u8>, String> {
        output(self.command().args(arguments), "Mercurial")
    }

    fn at(&self, time: Option<i64>) -> Option<&str> {
        let at = crate::latest(self.log.iter().map(|l| l.1), time)?;
        Some(&self.log[at].0)
    }
}

/// A file that was moved is told of as a copy, a file that's gone and one that's
/// new. Make that one change.
fn tidy(commit: &mut Commit) {
    let changes = std::mem::take(&mut commit.changes);
    let (copies, others): (Vec<Change>, Vec<Change>) =
        changes.into_iter().partition(|c| c.from.is_some());
    // Of two copies of a file that's gone, only one can be the file itself.
    let mut moved = Vec::new();
    for copy in &copies {
        let from = copy.from.as_ref().expect("copies have one");
        let is_gone = others.iter().any(|c| c.path == *from);
        if is_gone && !moved.contains(from) {
            moved.push(from.clone());
            commit.changes.push(copy.clone());
        }
    }
    let is_told = |c: &Change| {
        moved.contains(&c.path) || commit.changes.iter().any(|m: &Change| m.path == c.path)
    };
    let others: Vec<Change> = others.into_iter().filter(|c| !is_told(c)).collect();
    commit.changes.extend(others);
}

impl Source for Hg {
    fn system(&self) -> &'static str {
        "Mercurial"
    }

    fn commits(&mut self) -> Result<Vec<Commit>, String> {
        Ok(self.commits.clone())
    }

    fn files(&mut self, time: Option<i64>) -> Result<Vec<File>, String> {
        let Some(at) = self.at(time) else {
            return Ok(Vec::new());
        };
        let form = "{hash}\\0{type}\\0{path}\\0";
        let all = self.ask(&["manifest", "--debug", "-r", at, "-T", form])?;
        let parts: Vec<String> = all.split(|b| *b == 0).map(text).collect();
        let (files, _) = parts.as_chunks::<3>();
        // An "@" marks a symbolic link.
        let files = files.iter().filter(|[_, kind, _]| kind != "@");
        let file = |[hash, _, path]: &[String; 3]| File {
            path: path.clone(),
            // The hash includes where the file came from, so the same content can
            // have two. That only costs a second look.
            content: hash.clone(),
            size: None,
            disk: None,
        };
        Ok(files.map(file).collect())
    }

    fn contents(
        &mut self,
        time: Option<i64>,
        files: &[File],
        see: &mut dyn FnMut(usize, Vec<u8>),
    ) -> Result<(), String> {
        let Some(at) = self.at(time).filter(|_| !files.is_empty()) else {
            return Ok(());
        };
        // There can be too many names for a command line.
        let scratch = Scratch::new()?;
        let list = scratch.0.join("files");
        let names: String = files.iter().map(|f| format!("path:{}\0", f.path)).collect();
        std::fs::write(&list, names).map_err(|e| e.to_string())?;
        let which = format!("listfile0:{}", list.display());
        let form = format!("{{path}}\\0{{data}}{}", END.replace('\0', "\\0"));
        let all = self.ask(&["cat", "-r", at, "-T", &form, &which])?;
        let places = files.iter().enumerate();
        let places: HashMap<&str, usize> = places.map(|(i, f)| (&*f.path, i)).collect();
        for file in split(&all, END.as_bytes()) {
            if let Some(end) = file.iter().position(|b| *b == 0) {
                let (path, inside) = (text(&file[..end]), &file[end + 1..]);
                if let Some(&i) = places.get(&*path)
                    && inside.len() as u64 <= MAX_LOOK
                {
                    see(i, inside.to_vec());
                }
            }
        }
        Ok(())
    }

    fn most_versions(&self) -> usize {
        120
    }
}

/// The parts between `end`s.
fn split<'a>(mut all: &'a [u8], end: &[u8]) -> Vec<&'a [u8]> {
    let mut parts = Vec::new();
    while let Some(at) = all.windows(end.len()).position(|w| w == end) {
        parts.push(&all[..at]);
        all = &all[at + end.len()..];
    }
    parts
}
