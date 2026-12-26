//! Git, through its own program.

use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

use crate::{Change, Commit, File, MAX_LOOK, Source, output, text};

/// A Git repository.
pub struct Git {
    folder: PathBuf,
    /// The main line's commits and their times, earliest first.
    main: Vec<(String, i64)>,
    notes: Vec<String>,
}

/// Stops Git if reading ends early.
struct Running(Child);

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

impl Git {
    /// Open the repository in a folder.
    pub fn open(folder: &Path) -> Result<Self, String> {
        let mut git = Self {
            folder: folder.to_path_buf(),
            main: Vec::new(),
            notes: Vec::new(),
        };
        let shallow = git.ask(&["rev-parse", "--is-shallow-repository"])?;
        if text(&shallow).trim() == "true" {
            let note = "This is a shallow clone, so earlier commits are missing.";
            git.notes.push(note.into());
        }
        if git
            .ask(&["rev-parse", "--verify", "--quiet", "HEAD"])
            .is_err()
        {
            return Err("it has no commits yet".into());
        }
        let main = git.ask(&["log", "--first-parent", "--format=%H %ct", "HEAD"])?;
        for line in text(&main).lines().rev() {
            if let Some((hash, time)) = line.split_once(' ') {
                git.main.push((hash.into(), time.parse().unwrap_or(0)));
            }
        }
        Ok(git)
    }

    /// Git, set up to only read, and to run nothing that the repository's own
    /// settings name.
    fn command(&self) -> Command {
        let mut git = Command::new("git");
        git.arg("-C").arg(&self.folder);
        git.args(["--no-pager", "--literal-pathspecs"]);
        for setting in [
            "core.fsmonitor=false",
            "log.showSignature=false",
            "diff.external=",
        ] {
            git.args(["-c", setting]);
        }
        git.env("GIT_OPTIONAL_LOCKS", "0")
            .env("GIT_NO_LAZY_FETCH", "1")
            .env("GIT_TERMINAL_PROMPT", "0");
        git
    }

    fn ask(&self, arguments: &[&str]) -> Result<Vec<u8>, String> {
        output(self.command().args(arguments), "Git")
    }
}

impl Source for Git {
    fn system(&self) -> &'static str {
        "Git"
    }

    fn commits(&mut self) -> Result<Vec<Commit>, String> {
        // Merges only repeat what the merged commits did.
        let log = self.ask(&[
            "log",
            "--no-merges",
            "--date-order",
            "--name-status",
            "--find-renames",
            "--no-ext-diff",
            "--no-textconv",
            "-z",
            "--format=%x01%ct%x00%aN%x00%s",
            "HEAD",
        ])?;
        let mut commits = Vec::new();
        // Everything ends in a zero: the parts of a heading, then a letter and one
        // or two names for each file.
        let mut parts = log.split(|b| *b == 0).map(|p| match p {
            [b'\n', rest @ ..] => rest,
            p => p,
        });
        while let Some(part) = parts.next() {
            if let Some(time) = part.strip_prefix(b"\x01") {
                commits.push(Commit {
                    time: text(time).parse().unwrap_or(0),
                    author: text(parts.next().unwrap_or_default()),
                    subject: text(parts.next().unwrap_or_default()),
                    changes: Vec::new(),
                });
                continue;
            }
            let (Some(commit), Some(kind)) = (commits.last_mut(), part.first()) else {
                continue;
            };
            let from = match kind {
                b'R' => parts.next().map(text),
                // What a copy was made from didn't change.
                b'C' => {
                    parts.next();
                    None
                }
                _ => None,
            };
            if let Some(path) = parts.next() {
                commit.changes.push(Change {
                    path: text(path),
                    from,
                    is_folder: false,
                    is_new: matches!(kind, b'A' | b'C'),
                });
            }
        }
        commits.reverse();
        Ok(commits)
    }

    fn files(&mut self, time: Option<i64>) -> Result<Vec<File>, String> {
        let times = self.main.iter().map(|m| m.1);
        let Some(at) = crate::latest(times, time) else {
            return Ok(Vec::new());
        };
        let tree = self.ask(&["ls-tree", "-r", "-l", "-z", "--full-tree", &self.main[at].0])?;
        // "<mode> <kind> <hash> <size>\t<path>", with more spaces before short sizes.
        let entry = |line: &[u8]| {
            let tab = line.iter().position(|b| *b == b'\t')?;
            let about = text(&line[..tab]);
            let words: Vec<&str> = about.split_whitespace().collect();
            let [mode, "blob", hash, size] = words[..] else {
                return None;
            };
            // Leaves out symbolic links. Submodules aren't blobs.
            (mode != "120000").then(|| File {
                path: text(&line[tab + 1..]),
                content: hash.into(),
                size: size.parse().ok(),
                disk: None,
            })
        };
        Ok(tree.split(|b| *b == 0).filter_map(entry).collect())
    }

    fn contents(
        &mut self,
        _time: Option<i64>,
        files: &[File],
        see: &mut dyn FnMut(usize, Vec<u8>),
    ) -> Result<(), String> {
        // One process for all of them: starting one for each would take long.
        let mut running = self
            .command()
            .args(["cat-file", "--batch"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map(Running)
            .map_err(|e| format!("can't run Git: {e}"))?;
        let mut questions = running.0.stdin.take().expect("it's piped");
        let mut answers = BufReader::new(running.0.stdout.take().expect("it's piped"));
        let broken = |e: std::io::Error| format!("Git stopped: {e}");
        for (i, file) in files.iter().enumerate() {
            writeln!(questions, "{}", file.content).map_err(broken)?;
            questions.flush().map_err(broken)?;
            // The answer is "<hash> blob <size>", then the file and a line end.
            let mut heading = String::new();
            answers.read_line(&mut heading).map_err(broken)?;
            let size = heading.trim_end().rsplit(' ').next();
            let Some(size) = size.and_then(|s| s.parse::<u64>().ok()) else {
                continue;
            };
            if size > MAX_LOOK {
                std::io::copy(&mut answers.by_ref().take(size + 1), &mut std::io::sink())
                    .map_err(broken)?;
                continue;
            }
            let mut bytes = vec![0; size as usize + 1];
            answers.read_exact(&mut bytes).map_err(broken)?;
            bytes.pop();
            see(i, bytes);
        }
        Ok(())
    }

    fn notes(&self) -> Vec<String> {
        self.notes.clone()
    }
}
