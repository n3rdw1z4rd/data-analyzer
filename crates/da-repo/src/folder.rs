//! A plain folder, without any version control. Old code often has none.

use std::path::{Path, PathBuf};

use crate::{Commit, File, MAX_LOOK, Source};

/// Most files that are listed.
const MAX_FILES: usize = 300_000;
/// Folders full of what other people wrote, or what a program made.
const SKIPPED: [&str; 6] = [
    "node_modules",
    "bower_components",
    "__pycache__",
    "target",
    "venv",
    "CVS",
];

/// A folder.
pub struct Folder {
    folder: PathBuf,
}

impl Folder {
    /// Look at a folder.
    pub fn open(folder: &Path) -> Self {
        Self {
            folder: folder.to_path_buf(),
        }
    }
}

/// Every file below a folder, by its path from there. Leaves out hidden folders
/// and symbolic links.
pub(crate) fn walk(top: &Path) -> Result<Vec<String>, String> {
    let mut files = Vec::new();
    let mut waiting = vec![(top.to_path_buf(), String::new())];
    while let Some((folder, path)) = waiting.pop() {
        let entries = match std::fs::read_dir(&folder) {
            Ok(entries) => entries,
            Err(e) if path.is_empty() => return Err(e.to_string()),
            // One that may not be read is no reason to give up.
            Err(_) => continue,
        };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            let below = format!("{path}{name}");
            if kind.is_file() {
                files.push(below);
            } else if kind.is_dir() && !name.starts_with('.') && !SKIPPED.contains(&&*name) {
                waiting.push((entry.path(), below + "/"));
            }
            if files.len() > MAX_FILES {
                return Err(format!("there are over {MAX_FILES} files in it"));
            }
        }
    }
    files.sort_unstable();
    Ok(files)
}

/// Read a file, if it isn't too large.
pub(crate) fn look(path: &Path) -> Option<Vec<u8>> {
    let size = std::fs::metadata(path).ok()?.len();
    (size <= MAX_LOOK).then(|| std::fs::read(path).ok())?
}

impl Source for Folder {
    fn system(&self) -> &'static str {
        ""
    }

    fn commits(&mut self) -> Result<Vec<Commit>, String> {
        Ok(Vec::new())
    }

    fn files(&mut self, _time: Option<i64>) -> Result<Vec<File>, String> {
        let file = |path: String| File {
            content: path.clone(),
            path,
        };
        Ok(walk(&self.folder)?.into_iter().map(file).collect())
    }

    fn contents(
        &mut self,
        _time: Option<i64>,
        files: &[File],
        see: &mut dyn FnMut(usize, Vec<u8>),
    ) -> Result<(), String> {
        for (i, file) in files.iter().enumerate() {
            if let Some(bytes) = look(&self.folder.join(&file.path)) {
                see(i, bytes);
            }
        }
        Ok(())
    }

    fn notes(&self) -> Vec<String> {
        vec!["There's no version control here, so only the files as they are now.".into()]
    }
}
