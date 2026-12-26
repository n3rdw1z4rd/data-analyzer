//! Subversion, through its own program. Reads a working copy, or a repository that's
//! on this computer.

use std::path::{Path, PathBuf};
use std::process::Command;

use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};

use crate::folder::look;
use crate::{Change, Commit, File, Scratch, Source, first_line, output, text};

/// A Subversion repository.
pub struct Svn {
    /// Where it is, down to the folder being read.
    url: String,
    /// The working copy, if there is one.
    copy: Option<PathBuf>,
    /// Commits with their numbers, earliest first.
    log: Vec<(u64, Commit)>,
    notes: Vec<String>,
}

/// Whether this folder is a repository itself, rather than a working copy.
pub fn is_repository(folder: &Path) -> bool {
    let has = |name: &str| folder.join(name).exists();
    has("format") && has("db") && has("hooks")
}

fn command(name: &str) -> Command {
    let mut svn = Command::new(name);
    svn.arg("--non-interactive").env("LC_ALL", "C.UTF-8");
    svn
}

fn ask(arguments: &[&str]) -> Result<Vec<u8>, String> {
    output(command("svn").args(arguments), "Subversion")
}

impl Svn {
    /// Open a working copy, or a repository.
    pub fn open(folder: &Path) -> Result<Self, String> {
        let mut copy = (!is_repository(folder)).then(|| folder.to_path_buf());
        let start = match &copy {
            // An "@" in a name would otherwise start a revision.
            Some(copy) => format!("{}@", copy.display()),
            None => file_url(folder),
        };
        let info = ask(&["info", "--xml", "--", &start])?;
        let (mut url, mut root) = (String::new(), String::new());
        read_xml(&info, |name, _, inside| match name {
            "url" => url = inside.into(),
            "root" => root = inside.into(),
            _ => {}
        })?;
        // By custom everything's in "trunk", beside a copy for every branch.
        let mut below = decode(url.strip_prefix(&*root).unwrap_or(""));
        if below.is_empty() && ask(&["info", "--xml", "--", &format!("{url}/trunk@")]).is_ok() {
            url += "/trunk";
            below = "/trunk".into();
            copy = copy.map(|c| c.join("trunk")).filter(|c| c.is_dir());
        }
        let log = ask(&["log", "--xml", "--verbose", "--", &format!("{url}@")])?;
        let mut notes = Vec::new();
        if !url.starts_with("file:") {
            let note = "This repository is on a server, so imports are only known for the \
                        latest version. They're from the files in your working copy.";
            notes.push(note.into());
        }
        Ok(Self {
            log: read_log(&log, below)?,
            url,
            copy,
            notes,
        })
    }

    fn at(&self, time: Option<i64>) -> Option<String> {
        let at = crate::latest(self.log.iter().map(|l| l.1.time), time)?;
        Some(self.log[at].0.to_string())
    }
}

/// The address of a folder on this computer.
fn file_url(folder: &Path) -> String {
    let path = folder.to_string_lossy().replace('\\', "/");
    let mut url = String::from("file://");
    if !path.starts_with('/') {
        url.push('/');
    }
    for byte in path.bytes() {
        match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'/' | b'-' | b'_' | b'.' | b'~' | b':' => {
                url.push(byte as char);
            }
            _ => url += &format!("%{byte:02X}"),
        }
    }
    url
}

/// The reverse, for a part of an address.
fn decode(url: &str) -> String {
    let mut bytes = Vec::new();
    let mut rest = url.as_bytes();
    while let Some((&first, after)) = rest.split_first() {
        let code = (first == b'%' && after.len() >= 2)
            .then(|| std::str::from_utf8(&after[..2]).ok())
            .flatten()
            .and_then(|hex| u8::from_str_radix(hex, 16).ok());
        bytes.push(code.unwrap_or(first));
        rest = if code.is_some() { &after[2..] } else { after };
    }
    text(&bytes)
}

/// Go through XML, calling `see` at the end of each element with its name, its
/// attributes and the text in it.
fn read_xml(bytes: &[u8], mut see: impl FnMut(&str, &Attributes, &str)) -> Result<(), String> {
    let wrong = |e: String| format!("can't make sense of what Subversion says: {e}");
    let mut reader = Reader::from_reader(bytes);
    let mut open: Vec<(String, Attributes, String)> = Vec::new();
    loop {
        match reader.read_event().map_err(|e| wrong(e.to_string()))? {
            Event::Start(e) => open.push((text(e.name().as_ref()), attributes(&e), String::new())),
            Event::Empty(e) => see(&text(e.name().as_ref()), &attributes(&e), ""),
            Event::Text(t) => {
                if let Some(last) = open.last_mut() {
                    last.2 += &text(&t);
                }
            }
            // "&lt;" and the like come by themselves.
            Event::GeneralRef(r) => {
                if let Some(last) = open.last_mut() {
                    let named = quick_xml::escape::unescape(&format!("&{};", text(&r)))
                        .map(|c| c.into_owned());
                    last.2 += &named.unwrap_or_default();
                }
            }
            Event::End(_) => {
                if let Some((name, attributes, inside)) = open.pop() {
                    see(&name, &attributes, &inside);
                }
            }
            Event::Eof => return Ok(()),
            _ => {}
        }
    }
}

/// An element's attributes.
struct Attributes(Vec<(String, String)>);

impl Attributes {
    fn get(&self, name: &str) -> Option<&str> {
        let found = self.0.iter().find(|(n, _)| n == name);
        found.map(|(_, value)| value.as_str())
    }
}

fn attributes(element: &BytesStart) -> Attributes {
    let one = |a: quick_xml::events::attributes::Attribute| {
        let value = text(&a.value);
        let plain = quick_xml::escape::unescape(&value).map(|v| v.into_owned());
        (text(a.key.as_ref()), plain.unwrap_or(value))
    };
    Attributes(element.attributes().flatten().map(one).collect())
}

/// Read a log, latest first. `below` is the folder being read.
fn read_log(xml: &[u8], mut below: String) -> Result<Vec<(u64, Commit)>, String> {
    struct Entry {
        path: String,
        action: char,
        from: Option<String>,
        is_folder: bool,
    }
    let mut log = Vec::new();
    let mut commit = Commit::default();
    let mut entries: Vec<Entry> = Vec::new();
    read_xml(xml, |name, attributes, inside| match name {
        "author" => commit.author = inside.into(),
        "msg" => commit.subject = first_line(inside),
        "date" => commit.time = read_date(inside).unwrap_or(0),
        "path" => entries.push(Entry {
            path: inside.into(),
            action: attributes
                .get("action")
                .and_then(|a| a.chars().next())
                .unwrap_or('M'),
            from: attributes.get("copyfrom-path").map(String::from),
            is_folder: attributes.get("kind") == Some("dir"),
        }),
        "logentry" => {
            let mut commit = std::mem::take(&mut commit);
            let entries = std::mem::take(&mut entries);
            let inside = |path: &str| -> Option<String> {
                let rest = path.strip_prefix(&*below)?.strip_prefix('/')?;
                Some(rest.to_string())
            };
            let is_gone = |path: &str| {
                let mut gone = entries.iter().filter(|e| e.action == 'D');
                gone.any(|e| e.path == path)
            };
            let mut moved: Vec<&str> = Vec::new();
            for entry in entries.iter().filter(|e| e.action != 'D') {
                let from = entry.from.as_deref();
                let from = from.filter(|from| is_gone(from) && !moved.contains(from));
                let Some(path) = inside(&entry.path) else {
                    continue;
                };
                let from = from.and_then(|from| Some((from, inside(from)?)));
                if let Some((whole, _)) = from {
                    moved.push(whole);
                }
                // A folder by itself says nothing about files.
                if entry.is_folder && from.is_none() {
                    continue;
                }
                commit.changes.push(Change {
                    path,
                    from: from.map(|f| f.1),
                    is_folder: entry.is_folder,
                    is_new: entry.action == 'A',
                });
            }
            for entry in entries.iter().filter(|e| e.action == 'D' && !e.is_folder) {
                let path = inside(&entry.path).filter(|_| !moved.contains(&&*entry.path));
                commit.changes.extend(path.map(|path| Change {
                    path,
                    from: None,
                    is_folder: false,
                    is_new: false,
                }));
            }
            // The folder being read may itself have come from elsewhere.
            let came = entries.iter().find_map(|e| {
                let rest = below.strip_prefix(&*e.path)?;
                let is_it = rest.is_empty() || rest.starts_with('/');
                Some(format!("{}{rest}", e.from.as_ref().filter(|_| is_it)?))
            });
            if let Some(came) = came {
                below = came;
            }
            let number = attributes.get("revision").and_then(|r| r.parse().ok());
            log.push((number.unwrap_or(0), commit));
        }
        _ => {}
    })?;
    log.reverse();
    Ok(log)
}

/// A time such as `2009-04-07T17:50:01.123456Z`.
fn read_date(text: &str) -> Option<i64> {
    let whole = text.split(['.', 'Z']).next()?.replace('T', " ");
    da_core::time::parse(&whole, da_core::time::DateOrder::MonthFirst)
}

impl Source for Svn {
    fn system(&self) -> &'static str {
        "Subversion"
    }

    fn commits(&mut self) -> Result<Vec<Commit>, String> {
        Ok(self.log.iter().map(|l| l.1.clone()).collect())
    }

    fn files(&mut self, time: Option<i64>) -> Result<Vec<File>, String> {
        let Some(at) = self.at(time) else {
            return Ok(Vec::new());
        };
        // The last "@" says to follow what's there now back to that moment.
        let url = format!("{}@", self.url);
        let list = ask(&["list", "--xml", "--recursive", "-r", &at, "--", &url])?;
        let mut files = Vec::new();
        let (mut path, mut changed) = (String::new(), String::new());
        read_xml(&list, |name, attributes, inside| match name {
            "name" => path = inside.into(),
            "commit" => changed = attributes.get("revision").unwrap_or("").into(),
            "entry" if attributes.get("kind") == Some("file") => files.push(File {
                content: format!("{changed} {path}"),
                path: std::mem::take(&mut path),
                size: None,
                disk: None,
            }),
            _ => {}
        })?;
        Ok(files)
    }

    fn contents(
        &mut self,
        time: Option<i64>,
        files: &[File],
        see: &mut dyn FnMut(usize, Vec<u8>),
    ) -> Result<(), String> {
        if !self.url.starts_with("file:") {
            for (i, file) in files.iter().enumerate() {
                let path = self.copy.as_ref().map(|c| c.join(&file.path));
                if let Some(bytes) = path.and_then(|p| look(&p)) {
                    see(i, bytes);
                }
            }
            return Ok(());
        }
        if files.is_empty() {
            return Ok(());
        }
        let Some(at) = self.at(time) else {
            return Ok(());
        };
        // Everything at once: starting Subversion for each file would take long.
        let scratch = Scratch::new()?;
        let to = scratch.0.join("files");
        let url = format!("{}@", self.url);
        let mut svn = command("svn");
        svn.args(["export", "--quiet", "--ignore-externals", "-r", &at, "--"]);
        output(
            svn.arg(&url).arg(format!("{}@", to.display())),
            "Subversion",
        )?;
        for (i, file) in files.iter().enumerate() {
            // Symbolic links could lead anywhere.
            let path = to.join(&file.path);
            let is_file = std::fs::symlink_metadata(&path).is_ok_and(|m| m.is_file());
            if let Some(bytes) = is_file.then(|| look(&path)).flatten() {
                see(i, bytes);
            }
        }
        Ok(())
    }

    fn most_versions(&self) -> usize {
        60
    }

    fn knows_past_contents(&self) -> bool {
        self.url.starts_with("file:")
    }

    fn notes(&self) -> Vec<String> {
        self.notes.clone()
    }
}
