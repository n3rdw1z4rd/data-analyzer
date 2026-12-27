//! One folder of a repository, as if there were nothing else in it.

use std::path::{Component, Path};

use crate::{Change, Commit, File, Source};

/// A repository of which only one folder counts.
struct Within<S> {
    whole: S,
    /// The folder, with a `/` at its end.
    folder: String,
}

/// The part of a repository at `top` that's in the folder `path`.
pub(crate) fn part_of<S: Source + 'static>(whole: S, top: &Path, path: &Path) -> Box<dyn Source> {
    let below = path.strip_prefix(top).unwrap_or(Path::new(""));
    let parts = below.components().filter_map(|c| match c {
        Component::Normal(name) => Some(name.to_string_lossy() + "/"),
        _ => None,
    });
    let folder: String = parts.collect();
    match folder.as_str() {
        "" => Box::new(whole),
        _ => Box::new(Within { whole, folder }),
    }
}

impl<S> Within<S> {
    /// A path from the folder. `None` if it's somewhere else.
    fn path_here(&self, path: &str) -> Option<String> {
        path.strip_prefix(&self.folder).map(String::from)
    }

    /// What a change means here.
    fn change(&self, change: Change) -> Option<Change> {
        let path = self.path_here(&change.path)?;
        let from = change.from.as_ref().map(|from| self.path_here(from));
        // It came from elsewhere, so it wasn't here before.
        let came_in = from == Some(None);
        if came_in && change.is_folder {
            // There's nothing to call by another name. Its files are found anyway.
            return None;
        }
        Some(Change {
            path,
            from: from.flatten(),
            is_new: change.is_new || came_in,
            ..change
        })
    }
}

impl<S: Source> Source for Within<S> {
    fn system(&self) -> &'static str {
        self.whole.system()
    }

    fn commits(&mut self) -> Result<Vec<Commit>, String> {
        let mut commits = self.whole.commits()?;
        for commit in &mut commits {
            let changes = std::mem::take(&mut commit.changes).into_iter();
            commit.changes = changes.filter_map(|c| self.change(c)).collect();
        }
        commits.retain(|c| !c.changes.is_empty());
        Ok(commits)
    }

    fn files(&mut self, time: Option<i64>) -> Result<Vec<File>, String> {
        let files = self.whole.files(time)?;
        let here = |file: File| {
            let path = self.path_here(&file.path)?;
            Some(File { path, ..file })
        };
        let files: Vec<File> = files.into_iter().filter_map(here).collect();
        if files.is_empty() && time.is_none() {
            return Err(format!("{} has no files from this folder", self.system()));
        }
        Ok(files)
    }

    fn contents(
        &mut self,
        time: Option<i64>,
        files: &[File],
        see: &mut dyn FnMut(usize, Vec<u8>),
    ) -> Result<(), String> {
        let whole = |file: &File| File {
            path: format!("{}{}", self.folder, file.path),
            ..file.clone()
        };
        let files: Vec<File> = files.iter().map(whole).collect();
        self.whole.contents(time, &files, see)
    }

    fn most_versions(&self) -> usize {
        self.whole.most_versions()
    }

    fn knows_past_contents(&self) -> bool {
        self.whole.knows_past_contents()
    }

    fn notes(&self) -> Vec<String> {
        self.whole.notes()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moves_in_and_out_of_the_folder() {
        let within = Within {
            whole: crate::folder::Folder::open(Path::new("/r")),
            folder: "a/b/".into(),
        };
        let seen = |path: &str, from: Option<&str>, is_folder| {
            let from = from.map(String::from);
            let path = path.into();
            let is_new = false;
            let change = within.change(Change {
                path,
                from,
                is_folder,
                is_new,
            });
            change.map(|c| (c.path, c.from, c.is_new))
        };
        let some = |path: &str, from: Option<&str>, is_new| {
            Some((path.to_string(), from.map(String::from), is_new))
        };
        assert_eq!(seen("a/b/x", None, false), some("x", None, false));
        assert_eq!(seen("a/bc/x", None, false), None);
        assert_eq!(
            seen("a/b/y", Some("a/b/x"), false),
            some("y", Some("x"), false)
        );
        assert_eq!(seen("a/b/y", Some("a/x"), false), some("y", None, true));
        assert_eq!(seen("a/x", Some("a/b/y"), false), None);
        assert_eq!(
            seen("a/b/d", Some("a/b/c"), true),
            some("d", Some("c"), false)
        );
        assert_eq!(seen("a/b/d", Some("c"), true), None);
    }
}
