//! Puts unsaved changes aside when the app has to close without asking, as when it's
//! quit with Command+Q on a Mac. They're offered back at the next start.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// Where the project was saved, in the file put aside.
pub const FROM: &str = "rescued from";
/// What it was called.
pub const TITLE: &str = "rescued title";

/// The folder that its files are in.
pub const FILES: &str = "rescued files";

/// The file with what was put aside, whether it's there or not. `None` if the
/// system doesn't say where such things go.
pub fn file() -> Option<PathBuf> {
    kept("unsaved.network")
}

/// Where a file of the app's own goes, by its name.
pub fn kept(name: &str) -> Option<PathBuf> {
    let folder = folder(|name| std::env::var_os(name))?;
    Some(folder.join("data-analyzer").join(name))
}

/// Where each system wants apps to keep files of their own.
fn folder(variable: impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    let folder = |name| variable(name).filter(|v| !v.is_empty()).map(PathBuf::from);
    if cfg!(windows) {
        folder("LOCALAPPDATA")
    } else if cfg!(target_os = "macos") {
        Some(folder("HOME")?.join("Library/Application Support"))
    } else {
        let home = || Some(folder("HOME")?.join(".local/share"));
        folder("XDG_DATA_HOME").or_else(home)
    }
}

/// Add what's needed to carry on where it was left.
pub fn describe(
    view: &mut BTreeMap<String, String>,
    title: &str,
    saved_at: Option<&Path>,
    files: Option<&Path>,
) {
    view.insert(TITLE.into(), title.into());
    // A path that isn't proper text is left out; then saving asks where.
    if let Some(path) = saved_at.and_then(Path::to_str) {
        view.insert(FROM.into(), path.into());
    }
    if let Some(path) = files.and_then(Path::to_str) {
        view.insert(FILES.into(), path.into());
    }
}

/// Forget what was put aside.
pub fn discard() {
    if let Some(file) = file() {
        // Nothing there is fine too.
        let _ = std::fs::remove_file(file);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn has_a_place_on_every_system() {
        let all = |name: &str| Some(OsString::from(format!("/{name}")));
        assert!(folder(all).is_some());
        assert_eq!(folder(|_| None), None);
        assert_eq!(folder(|_| Some(OsString::new())), None);
    }
}
