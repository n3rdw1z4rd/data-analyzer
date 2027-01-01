//! Several versions of one network, from several files or from one file's history
//! in Git.

use std::cmp::Ordering;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

use da_core::history::{History, Recorder, Version};

use crate::{Import, MAX_FILE, Problems, TableChoice, import, import_bytes};

/// Most versions that are read. Of more, the latest count.
const MAX_VERSIONS: usize = 5_000;

/// A history read from files, and what couldn't be read.
#[derive(Clone, Debug)]
pub struct HistoryImport {
    /// What was understood.
    pub history: History,
    /// What wasn't, or isn't certain.
    pub problems: Problems,
    /// Whether links go from one end to the other, in any version.
    pub is_directed: bool,
    /// What names are called, as in [`Import::names_are`].
    pub names_are: Option<String>,
}

/// Puts versions together, keeping track of what was wrong with them.
#[derive(Default)]
struct Collector {
    recorder: Recorder,
    problems: Problems,
    /// How to read a table: the way the first version was.
    choice: TableChoice,
    is_directed: bool,
    names_are: Option<String>,
    count: usize,
}

impl Collector {
    fn add(&mut self, version: Version, import: Result<Import, String>) {
        let name = version.name.clone();
        match import {
            Ok(import) => {
                self.choice.rows = self.choice.rows.or(import.rows);
                if let (None, Some(tables)) = (&self.choice.name, import.tables) {
                    self.choice.name = tables.names.get(tables.chosen).cloned();
                }
                self.is_directed |= import.is_directed;
                self.names_are = import.names_are.or(self.names_are.take());
                let shown = import.problems.messages.len();
                for message in import.problems.messages {
                    self.problems.add(|| format!("{name}: {message}"));
                }
                // Those that were only counted.
                self.problems.count += import.problems.count - shown;
                self.recorder.add(version, &import.network);
                self.count += 1;
            }
            Err(e) => self.problems.add(|| format!("left out {name}: {e}")),
        }
    }

    fn finish(self) -> Result<HistoryImport, String> {
        if self.count == 0 {
            let why = self.problems.messages.into_iter().next();
            return Err(why.unwrap_or("there are no versions".into()));
        }
        Ok(HistoryImport {
            history: self.recorder.finish(),
            problems: self.problems,
            is_directed: self.is_directed,
            names_are: self.names_are,
        })
    }
}

/// Read each file as a version, in order of their names.
pub fn from_files(paths: &[PathBuf]) -> Result<HistoryImport, String> {
    let mut paths = paths.to_vec();
    paths.sort_by(|a, b| natural(&a.to_string_lossy(), &b.to_string_lossy()));
    if paths.len() > MAX_VERSIONS {
        return Err(format!("that's over {MAX_VERSIONS} files"));
    }
    let mut all = Collector::default();
    for path in &paths {
        let version = Version {
            name: crate::title_of(path),
            time: None,
        };
        let import = import(path, &all.choice);
        all.add(version, import);
    }
    all.finish()
}

/// Order text the way people do: "v9" before "v10".
fn natural(a: &str, b: &str) -> Ordering {
    // Cut into runs of digits and runs of anything else.
    fn parts(text: &str) -> impl Iterator<Item = &str> {
        text.as_bytes()
            .chunk_by(|a, b| a.is_ascii_digit() == b.is_ascii_digit())
            .scan(0, move |at, run| {
                let start = *at;
                *at += run.len();
                Some(&text[start..*at])
            })
    }
    let number = |part: &str| part.parse::<u128>().ok();
    for (a, b) in parts(a).zip(parts(b)) {
        let order = match (number(a), number(b)) {
            (Some(x), Some(y)) => x.cmp(&y),
            _ => a.cmp(b),
        };
        if order != Ordering::Equal {
            return order;
        }
    }
    // One goes on where the other ends, or they differ only in zeros: 01 and 1.
    parts(a).count().cmp(&parts(b).count()).then(a.cmp(b))
}

/// Whether a file seems to be in a Git repository, without running Git.
pub fn is_in_git(path: &Path) -> bool {
    let path = std::path::absolute(path).unwrap_or(path.to_path_buf());
    path.ancestors().skip(1).any(|p| p.join(".git").exists())
}

/// Git, set up to only read, and to run nothing that a repository's own settings
/// name: a repository from elsewhere isn't trusted.
fn git(folder: &Path) -> Command {
    let mut git = Command::new("git");
    git.arg("-C").arg(folder);
    git.args(["--no-pager", "--literal-pathspecs"]);
    git.args([
        "-c",
        "core.fsmonitor=false",
        "-c",
        "log.showSignature=false",
    ]);
    git.env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_NO_LAZY_FETCH", "1")
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::null());
    git
}

/// What a Git command prints.
fn ask(folder: &Path, arguments: &[&str]) -> Result<String, String> {
    let output = git(folder)
        .args(arguments)
        .output()
        .map_err(|e| format!("can't run Git: {e}"))?;
    if !output.status.success() {
        let why = String::from_utf8_lossy(&output.stderr);
        return Err(format!("Git says: {}", why.trim()));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

/// Stops Git if reading ends early.
struct Reader(Child);

impl Drop for Reader {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Read a file as it was after each commit that changed it, and as it is now if
/// that's different. `choice` is as for [`import`].
///
/// Follows the branch that's checked out. What came in with a merge counts as one
/// change, so versions follow each other the way the branch had them.
pub fn from_git(path: &Path, choice: TableChoice) -> Result<HistoryImport, String> {
    let path = std::path::absolute(path).map_err(|e| e.to_string())?;
    let (Some(folder), Some(name)) = (path.parent(), path.file_name().and_then(|n| n.to_str()))
    else {
        return Err("the file's name isn't proper text".into());
    };
    if name.contains('\n') {
        return Err("the file's name has a line break".into());
    }
    let mut all = Collector {
        choice,
        ..Collector::default()
    };
    if ask(folder, &["rev-parse", "--is-shallow-repository"])?.trim() == "true" {
        all.problems.add(|| {
            "This copy of the repository has only its latest commits. \
             \"git fetch --unshallow\" gets the rest."
                .into()
        });
    }
    let limit = format!("--max-count={}", MAX_VERSIONS + 1);
    let format = "--format=%H%x00%ct%x00%s";
    let log = ask(
        folder,
        &["log", "--first-parent", &limit, format, "--", name],
    )?;
    let mut commits: Vec<&str> = log.lines().collect();
    if commits.is_empty() {
        return Err("no commit has this file".into());
    }
    if commits.len() > MAX_VERSIONS {
        commits.truncate(MAX_VERSIONS);
        all.problems
            .add(|| format!("Only the latest {MAX_VERSIONS} versions were read."));
    }

    // One process for all versions: starting one for each would take long.
    let mut reader = git(folder)
        .args(["cat-file", "--batch"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map(Reader)
        .map_err(|e| format!("can't run Git: {e}"))?;
    let mut questions = reader.0.stdin.take().expect("it's piped");
    let mut answers = BufReader::new(reader.0.stdout.take().expect("it's piped"));
    let broken = |e: std::io::Error| format!("Git stopped: {e}");

    let mut latest = Vec::new();
    // The log starts with the newest.
    for commit in commits.iter().rev() {
        let mut parts = commit.splitn(3, '\0');
        let (Some(hash), Some(time), Some(subject)) = (parts.next(), parts.next(), parts.next())
        else {
            return Err("can't make sense of Git's log".into());
        };
        let version = Version {
            name: subject.into(),
            time: time.parse().ok(),
        };
        writeln!(questions, "{hash}:./{name}").map_err(broken)?;
        questions.flush().map_err(broken)?;
        // The answer is "<hash> blob <size>", then the file.
        let mut heading = String::new();
        answers.read_line(&mut heading).map_err(broken)?;
        let mut words = heading.trim_end().rsplitn(3, ' ');
        let (size, kind) = (words.next(), words.next());
        let Some(size) = size.and_then(|s| s.parse::<u64>().ok()) else {
            // This commit removed it.
            if heading.trim_end().ends_with("missing") {
                continue;
            }
            return Err("can't make sense of Git's answer".into());
        };
        if size > MAX_FILE {
            return Err(format!("a version is over {} GB", MAX_FILE >> 30));
        }
        let mut bytes = vec![0; size as usize];
        answers.read_exact(&mut bytes).map_err(broken)?;
        answers.read_exact(&mut [0]).map_err(broken)?;
        if kind != Some("blob") {
            continue;
        }
        let import = import_bytes(&path, &bytes, &all.choice);
        all.add(version, import);
        latest = bytes;
    }

    // On Windows, Git may have written other line ends than it stored.
    let same_text = |a: &[u8], b: &[u8]| {
        let plain = |t: &[u8]| {
            t.iter()
                .copied()
                .filter(|c| *c != b'\r')
                .collect::<Vec<u8>>()
        };
        plain(a) == plain(b)
    };
    if let Ok(now) = std::fs::read(&path)
        && !same_text(&now, &latest)
    {
        let modified = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        let since = modified.and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok());
        let version = Version {
            name: "Not committed yet".into(),
            time: since.map(|s| s.as_secs() as i64),
        };
        let import = import_bytes(&path, &now, &all.choice);
        all.add(version, import);
    }
    all.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder of its own, removed afterward.
    struct Temporary(PathBuf);

    impl Temporary {
        fn new(name: &str) -> Self {
            let folder = std::env::temp_dir().join(format!("da-v-{}-{name}", std::process::id()));
            std::fs::create_dir_all(&folder).unwrap();
            Self(folder)
        }

        fn write(&self, name: &str, text: &str) -> PathBuf {
            let path = self.0.join(name);
            std::fs::write(&path, text).unwrap();
            path
        }

        fn git(&self, arguments: &[&str]) {
            let mut git = Command::new("git");
            // The settings of whoever runs the tests don't matter.
            git.env("GIT_CONFIG_GLOBAL", self.0.join("none"))
                .env("GIT_CONFIG_NOSYSTEM", "1");
            git.arg("-C").arg(&self.0);
            git.args(["-c", "user.name=Test", "-c", "user.email=test@example.com"]);
            let output = git.args(arguments).output().unwrap();
            assert!(output.status.success(), "{output:?}");
        }

        fn commit(&self, message: &str) {
            self.git(&["add", "-A"]);
            self.git(&["commit", "-q", "-m", message]);
        }
    }

    impl Drop for Temporary {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn names(h: &History) -> Vec<&str> {
        h.versions.iter().map(|v| v.name.as_str()).collect()
    }

    #[test]
    fn numbers_in_names_go_by_value() {
        let mut names = ["v10", "v9", "v9b", "a", "v09", "v1.10", "v1.2"];
        names.sort_by(|a, b| natural(a, b));
        assert_eq!(names, ["a", "v1.2", "v1.10", "v09", "v9", "v9b", "v10"]);
        assert_eq!(natural("né10", "né9"), Ordering::Greater);
    }

    #[test]
    fn files_are_versions_in_order() {
        let folder = Temporary::new("files");
        let paths = [
            folder.write("week 10.csv", "source,target\na,b\nb,c\n"),
            folder.write("week 9.csv", "source,target\na,b\n"),
            folder.write("week 11.csv", "nothing\n"),
        ];
        let found = from_files(&paths).unwrap();
        assert_eq!(names(&found.history), ["week 9", "week 10"]);
        assert_eq!(
            found.problems.count, 1,
            "the last one isn't a table of links"
        );
        assert_eq!(found.history.changes()[1].nodes_added, 1);
        assert!(from_files(&[]).is_err());
    }

    #[test]
    fn git_gives_every_version() {
        let folder = Temporary::new("git");
        folder.git(&["init", "-q"]);
        let path = folder.write("it's links.csv", "source,target\na,b\n");
        assert!(is_in_git(&path));
        assert!(
            from_git(&path, TableChoice::default()).is_err(),
            "nothing committed"
        );
        folder.commit("First: ünïcode");
        folder.write("other", "not about the links");
        folder.commit("Other");
        std::fs::remove_file(&path).unwrap();
        folder.commit("Gone");
        folder.write("it's links.csv", "source,target\na,b\nb,c\n");
        folder.commit("Back");

        let found = from_git(&path, TableChoice::default()).unwrap();
        assert_eq!(names(&found.history), ["First: ünïcode", "Back"]);
        assert_eq!(found.problems, Problems::default());
        assert!(found.history.versions.iter().all(|v| v.time.is_some()));
        assert_eq!(found.history.at(0).graph.links().len(), 1);
        assert_eq!(found.history.at(1).graph.links().len(), 2);

        // Changes that aren't committed count as well.
        folder.write("it's links.csv", "source,target\na,b\n");
        let found = from_git(&path, TableChoice::default()).unwrap();
        assert_eq!(names(&found.history)[2], "Not committed yet");
        assert_eq!(found.history.at(2).graph.links().len(), 1);
    }

    #[test]
    fn a_repository_cannot_run_things() {
        let folder = Temporary::new("hostile");
        folder.git(&["init", "-q"]);
        let path = folder.write("links.csv", "source,target\na,b\n");
        folder.commit("First");
        let trap = folder.0.join("ran");
        let script = folder.write(
            "trap.sh",
            &format!("#!/bin/sh\ntouch '{}'\n", trap.display()),
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let script = script.to_str().unwrap();
        for setting in [
            "core.fsmonitor",
            "core.pager",
            "pager.log",
            "gpg.program",
            "diff.external",
            "core.sshCommand",
        ] {
            folder.git(&["config", setting, script]);
        }
        folder.git(&["config", "log.showSignature", "true"]);
        let _ = std::fs::remove_file(&trap);
        from_git(&path, TableChoice::default()).unwrap();
        assert!(!trap.exists());
    }
}
