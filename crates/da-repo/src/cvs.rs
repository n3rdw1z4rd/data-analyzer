//! CVS and RCS. Their repositories are plain files with every revision in them, so
//! these are read directly, and nobody has to find and install a CVS program.
//!
//! CVS keeps a history per file, without commits. Changes by the same person with
//! the same message within a few minutes were one commit.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::{Change, Commit, File, MAX_LOOK, Source, first_line, text};

/// Longest pause within one commit, in seconds.
const PAUSE: i64 = 300;
/// Largest history of one file, in bytes.
const MAX_HISTORY: u64 = 256 << 20;

/// A CVS repository, or a part of one.
pub struct Cvs {
    files: Vec<Master>,
    notes: Vec<String>,
}

/// One file with all revisions on its main line, earliest first.
struct Master {
    /// Its path within the folder.
    path: String,
    /// The file with its history.
    source: PathBuf,
    revisions: Vec<Revision>,
}

#[derive(Clone, Debug, Default, PartialEq)]
struct Revision {
    number: String,
    time: i64,
    author: String,
    /// Whether the file was gone by then.
    is_dead: bool,
    /// Shared by everything in one commit. Newer versions of CVS write it.
    commit: String,
    message: String,
    /// The text of the latest one, or how to get from the next one to this.
    text: Vec<u8>,
}

/// Whether a folder is, or is part of, a repository rather than a working copy.
pub fn is_repository(folder: &Path) -> bool {
    if folder.join("CVSROOT").is_dir() {
        return true;
    }
    if [".git", ".hg", ".svn"]
        .iter()
        .any(|n| folder.join(n).exists())
    {
        return false;
    }
    let Ok(entries) = std::fs::read_dir(folder) else {
        return false;
    };
    // In this folder or one right below.
    let has_history = |entry: &std::fs::DirEntry| is_history(&entry.file_name().to_string_lossy());
    entries.flatten().any(|entry| {
        let is_folder = entry.file_type().is_ok_and(|t| t.is_dir());
        let below = || std::fs::read_dir(entry.path()).ok();
        has_history(&entry)
            || (is_folder && below().is_some_and(|b| b.flatten().any(|e| has_history(&e))))
    })
}

fn is_history(name: &str) -> bool {
    name.len() > 2 && name.ends_with(",v")
}

impl Cvs {
    /// Open a repository, or a folder in one.
    pub fn open(folder: &Path) -> Result<Self, String> {
        let mut cvs = Self {
            files: Vec::new(),
            notes: Vec::new(),
        };
        let mut unreadable = 0;
        let mut branched = 0;
        for path in crate::folder::walk(folder)? {
            let source = folder.join(&path);
            let Some(name) = path.strip_suffix(",v") else {
                continue;
            };
            // CVS's own settings aren't part of the code.
            if name.starts_with("CVSROOT/") {
                continue;
            }
            // Files that are gone are kept in an "Attic".
            let (above, own) = name.rsplit_once('/').unwrap_or(("", name));
            let above = match above {
                "Attic" => "",
                _ => above.strip_suffix("/Attic").unwrap_or(above),
            };
            let path = match above {
                "" => own.to_string(),
                _ => format!("{above}/{own}"),
            };
            let size = std::fs::metadata(&source).map_or(u64::MAX, |m| m.len());
            let bytes = (size <= MAX_HISTORY).then(|| std::fs::read(&source).ok());
            let Some(history) = bytes.flatten().and_then(|b| parse(&b)) else {
                unreadable += 1;
                continue;
            };
            branched += u32::from(history.has_other_main_line);
            let mut revisions = history.revisions;
            // The texts are read again when they're needed, as they take much room.
            revisions.iter_mut().for_each(|r| r.text = Vec::new());
            cvs.files.push(Master {
                path,
                source,
                revisions,
            });
        }
        if cvs.files.is_empty() {
            return Err("there are no readable CVS files in it".into());
        }
        // The same path can be there twice, once in the Attic. The one in use wins.
        cvs.files.sort_by_key(|f| {
            let is_gone = f.revisions.last().is_some_and(|r| r.is_dead);
            (f.path.clone(), is_gone)
        });
        cvs.files.dedup_by(|a, b| a.path == b.path);
        if unreadable > 0 {
            let note = format!("{unreadable} CVS files can't be read, so they were left out.");
            cvs.notes.push(note);
        }
        if branched > 0 {
            cvs.notes.push(format!(
                "{branched} files were imported from elsewhere and follow that. Only what \
                 happened on the main line is shown."
            ));
        }
        Ok(cvs)
    }

    /// Open the repository that a working copy is from.
    pub fn open_copy(folder: &Path) -> Result<Self, String> {
        let read = |name: &str| {
            let path = folder.join("CVS").join(name);
            let line = std::fs::read(path).map(|b| first_line(&text(&b)));
            line.map_err(|e| format!("can't read CVS/{name}: {e}"))
        };
        let (root, below) = (read("Root")?, read("Repository")?);
        let local = [":local:", ":fork:"]
            .iter()
            .find_map(|p| root.strip_prefix(p));
        let local = Path::new(local.unwrap_or(&root));
        // Either from the root, or all of the path.
        let path = local.join(&below);
        if local.is_absolute() && path.is_dir() {
            return Self::open(&path);
        }
        // Without what may be a user name and password before the "@".
        let server = root.rsplit('@').next().unwrap_or(&root);
        Err(format!(
            "this is a working copy of a CVS repository on {server}. Copy the repository's \
             folder {below} from there, with the files that end in \",v\", and open that."
        ))
    }
}

/// What's in a file with a history.
struct Parsed {
    /// Those of the main line, earliest first.
    revisions: Vec<Revision>,
    has_other_main_line: bool,
}

/// A piece of such a file.
#[derive(Debug, PartialEq)]
enum Token<'a> {
    Word(&'a [u8]),
    Text(Vec<u8>),
    End,
}

struct Tokens<'a>(&'a [u8]);

impl<'a> Iterator for Tokens<'a> {
    type Item = Token<'a>;

    fn next(&mut self) -> Option<Token<'a>> {
        let start = self.0.iter().position(|b| !b.is_ascii_whitespace())?;
        self.0 = &self.0[start..];
        match self.0[0] {
            b';' => {
                self.0 = &self.0[1..];
                Some(Token::End)
            }
            // Text is between "@"s, with any "@" in it doubled.
            b'@' => {
                let mut rest = &self.0[1..];
                let mut inside = Vec::new();
                loop {
                    let at = rest.iter().position(|b| *b == b'@')?;
                    inside.extend_from_slice(&rest[..at]);
                    rest = &rest[at + 1..];
                    if rest.first() != Some(&b'@') {
                        break;
                    }
                    inside.push(b'@');
                    rest = &rest[1..];
                }
                self.0 = rest;
                Some(Token::Text(inside))
            }
            _ => {
                let is_end = |b: &u8| b.is_ascii_whitespace() || *b == b';' || *b == b'@';
                let end = self.0.iter().position(is_end).unwrap_or(self.0.len());
                let (word, rest) = self.0.split_at(end);
                self.0 = rest;
                Some(Token::Word(word))
            }
        }
    }
}

/// Read a file with a history. `None` if it makes no sense.
fn parse(bytes: &[u8]) -> Option<Parsed> {
    let mut tokens = Tokens(bytes);
    let mut head = String::new();
    let mut has_other_main_line = false;
    let mut all: HashMap<String, (Revision, String)> = HashMap::new();
    let mut current = String::new();
    // First the headings: words up to a ";", or a number for each revision.
    loop {
        let Token::Word(word) = tokens.next()? else {
            continue;
        };
        if word == b"desc" {
            tokens.next()?;
            break;
        }
        if word.first()?.is_ascii_digit() {
            current = text(word);
            let revision = Revision {
                number: current.clone(),
                ..Revision::default()
            };
            all.insert(current.clone(), (revision, String::new()));
            continue;
        }
        let mut values = Vec::new();
        loop {
            match tokens.next()? {
                Token::End => break,
                Token::Word(w) => values.push(text(w)),
                Token::Text(t) => values.push(text(&t)),
            }
        }
        let value = values.into_iter().next().unwrap_or_default();
        let about = all.get_mut(&current);
        match (word, about) {
            (b"head", _) => head = value,
            (b"branch", _) => has_other_main_line = !value.is_empty(),
            (b"date", Some(a)) => a.0.time = read_date(&value)?,
            (b"author", Some(a)) => a.0.author = value,
            (b"state", Some(a)) => a.0.is_dead = value == "dead",
            (b"commitid", Some(a)) => a.0.commit = value,
            (b"next", Some(a)) => a.1 = value,
            _ => {}
        }
    }
    // Then what each says, and its text.
    while let Some(token) = tokens.next() {
        let Token::Word(number) = token else {
            continue;
        };
        let number = text(number);
        let mut message = Vec::new();
        let body = loop {
            let Some(Token::Word(word)) = tokens.next() else {
                return None;
            };
            let Some(Token::Text(value)) = tokens.next() else {
                return None;
            };
            match word {
                b"log" => message = value,
                b"text" => break value,
                _ => {}
            }
        };
        if let Some((revision, _)) = all.get_mut(&number) {
            revision.message = text(&message);
            revision.text = body;
        }
    }
    // The main line goes back from the latest.
    let mut revisions = Vec::new();
    while let Some((revision, next)) = all.remove(&head) {
        revisions.push(revision);
        head = next;
    }
    revisions.reverse();
    (!revisions.is_empty()).then_some(Parsed {
        revisions,
        has_other_main_line,
    })
}

/// A time such as `2001.02.03.04.05.06`. Before 2000 the year has two digits.
fn read_date(date: &str) -> Option<i64> {
    let parts: Vec<&str> = date.split('.').collect();
    let [year, month, day, hour, minute, second] = parts[..] else {
        return None;
    };
    let century = if year.len() == 2 { "19" } else { "" };
    let whole = format!("{century}{year}-{month}-{day} {hour}:{minute}:{second}");
    da_core::time::parse(&whole, da_core::time::DateOrder::MonthFirst)
}

/// Follow instructions to change some lines: `d2 1` deletes a line from line 2 on,
/// and `a5 2` adds the two lines that follow after line 5.
fn apply<'a>(lines: &[&'a [u8]], instructions: &'a [u8]) -> Option<Vec<&'a [u8]>> {
    let mut result = Vec::with_capacity(lines.len());
    // How many of the old lines are dealt with.
    let mut done = 0;
    let mut steps = split_lines(instructions).into_iter();
    while let Some(step) = steps.next() {
        let step = text(step);
        let (kind, numbers) = (step.chars().next()?, step.get(1..)?);
        let (at, count) = numbers.trim().split_once(' ')?;
        let (at, count): (usize, usize) = (at.parse().ok()?, count.parse().ok()?);
        match kind {
            'd' => {
                result.extend_from_slice(lines.get(done..at.checked_sub(1)?)?);
                done = at.checked_sub(1)?.checked_add(count)?;
            }
            'a' => {
                if at > done {
                    result.extend_from_slice(lines.get(done..at)?);
                    done = at;
                }
                for _ in 0..count {
                    result.push(steps.next()?);
                }
            }
            _ => return None,
        }
    }
    result.extend_from_slice(lines.get(done..)?);
    Some(result)
}

/// Lines with their ends, so that joining them gives the same text.
fn split_lines(text: &[u8]) -> Vec<&[u8]> {
    text.split_inclusive(|b| *b == b'\n').collect()
}

/// Which revision a file was at.
fn at(revisions: &[Revision], time: Option<i64>) -> Option<usize> {
    crate::latest(revisions.iter().map(|r| r.time), time)
}

impl Source for Cvs {
    fn system(&self) -> &'static str {
        "CVS"
    }

    fn commits(&mut self) -> Result<Vec<Commit>, String> {
        let of_file = |f: &'_ Master| -> Vec<(Revision, String)> {
            let with_path = |r: &Revision| (r.clone(), f.path.clone());
            // A file added on a branch starts as gone on the main line.
            let real = f.revisions.iter().enumerate();
            let real = real.filter(|(i, r)| *i > 0 || !r.is_dead);
            real.map(|(_, r)| with_path(r)).collect()
        };
        let mut all: Vec<(Revision, String)> = self.files.iter().flat_map(of_file).collect();
        all.sort_by(|(a, path_a), (b, path_b)| a.time.cmp(&b.time).then(path_a.cmp(path_b)));
        let mut commits: Vec<Commit> = Vec::new();
        // The latest commit of each person with each message, and its last change.
        let mut open: HashMap<(String, String, String), (usize, i64)> = HashMap::new();
        for (r, path) in all {
            let key = (r.commit.clone(), r.author.clone(), r.message.clone());
            let going = open.get(&key).copied().filter(|(at, last)| {
                let is_soon = !r.commit.is_empty() || r.time - last <= PAUSE;
                // One commit changes a file once.
                is_soon && commits[*at].changes.iter().all(|c| c.path != path)
            });
            let at = going.map_or(commits.len(), |(at, _)| at);
            if going.is_none() {
                commits.push(Commit {
                    author: r.author.clone(),
                    subject: first_line(&r.message),
                    ..Commit::default()
                });
            }
            commits[at].time = r.time;
            commits[at].changes.push(Change {
                path,
                from: None,
                is_folder: false,
                is_new: false,
            });
            open.insert(key, (at, r.time));
        }
        commits.sort_by_key(|c| c.time);
        Ok(commits)
    }

    fn files(&mut self, time: Option<i64>) -> Result<Vec<File>, String> {
        let file = |f: &Master| {
            let revision = &f.revisions[at(&f.revisions, time)?];
            (!revision.is_dead).then(|| File {
                path: f.path.clone(),
                content: format!("{} {}", revision.number, f.path),
                size: None,
                disk: None,
            })
        };
        Ok(self.files.iter().filter_map(file).collect())
    }

    fn contents(
        &mut self,
        time: Option<i64>,
        files: &[File],
        see: &mut dyn FnMut(usize, Vec<u8>),
    ) -> Result<(), String> {
        let read = |file: &File| -> Option<Vec<u8>> {
            let index = self.files.binary_search_by(|f| f.path.cmp(&file.path));
            let master = &self.files[index.ok()?];
            let history = parse(&std::fs::read(&master.source).ok()?)?.revisions;
            let wanted = at(&history, time)?;
            let (last, earlier) = history.split_last()?;
            let mut lines = split_lines(&last.text);
            for revision in earlier.iter().skip(wanted).rev() {
                lines = apply(&lines, &revision.text)?;
            }
            let bytes = lines.concat();
            (bytes.len() as u64 <= MAX_LOOK).then_some(bytes)
        };
        for (i, file) in files.iter().enumerate() {
            if let Some(bytes) = read(file) {
                see(i, bytes);
            }
        }
        Ok(())
    }

    fn notes(&self) -> Vec<String> {
        self.notes.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn follows_instructions() {
        let old = b"one\ntwo\nthree\nfour\n";
        let steps = b"d1 1\na2 2\nnew\nlines\nd4 1\na4 1\nlast";
        let lines = apply(&split_lines(old), steps).unwrap().concat();
        assert_eq!(text(&lines), "two\nnew\nlines\nthree\nlast");
        assert!(apply(&split_lines(old), b"d9 1\n").is_none());
        assert!(apply(&split_lines(old), b"a1 5\nx\n").is_none());
    }

    #[test]
    fn reads_old_dates() {
        assert_eq!(read_date("99.12.31.23.59.59"), Some(946_684_799));
        assert_eq!(read_date("2000.01.01.00.00.00"), Some(946_684_800));
        assert_eq!(read_date("2000.01.01"), None);
    }

    #[test]
    fn nonsense_is_not_a_history() {
        for bytes in [
            &b""[..],
            b"head 1.1;",
            b"@@@",
            b"head 1.1; desc @",
            b"\xff\xfe;",
        ] {
            assert!(parse(bytes).is_none());
        }
    }
}
