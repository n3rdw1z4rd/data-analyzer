//! Remembers which folder the files of a project are in, on this computer only. The
//! project itself doesn't say, since it may be given to someone else.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::rescue;

/// The folder of each project, by where that's saved.
type Folders = BTreeMap<String, String>;

fn file() -> Option<PathBuf> {
    rescue::kept("folders.toml")
}

fn read(file: &Path) -> Folders {
    let text = std::fs::read_to_string(file).unwrap_or_default();
    toml::from_str(&text).unwrap_or_default()
}

/// A path as text that's the same wherever the app is started from.
fn name(path: &Path) -> Option<String> {
    Some(std::path::absolute(path).ok()?.to_str()?.into())
}

/// The folder that a project's files are in, if that's known.
pub fn recall(project: &Path) -> Option<PathBuf> {
    recall_from(&file()?, project)
}

fn recall_from(file: &Path, project: &Path) -> Option<PathBuf> {
    read(file).remove(&name(project)?).map(PathBuf::from)
}

/// Write down which folder a project's files are in. It's only a convenience, so it's no
/// problem if that fails.
pub fn remember(project: &Path, folder: &Path) {
    if let Some(file) = file() {
        remember_in(&file, project, folder);
    }
}

fn remember_in(file: &Path, project: &Path, folder: &Path) {
    let (Some(project), Some(folder)) = (name(project), name(folder)) else {
        return;
    };
    let mut folders = read(file);
    if folders.get(&project) == Some(&folder) {
        return;
    }
    // Projects that are gone needn't be remembered.
    folders.retain(|project, _| Path::new(project).exists());
    folders.insert(project, folder);
    if let (Some(place), Ok(text)) = (file.parent(), toml::to_string(&folders)) {
        let _ = std::fs::create_dir_all(place);
        let _ = std::fs::write(file, text);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remembers_folders_of_projects_that_are_there() {
        let place = std::env::temp_dir().join(format!("da-sources-{}", std::process::id()));
        std::fs::create_dir_all(&place).unwrap();
        let file = place.join("folders.toml");
        let (a, b) = (place.join("a.network"), place.join("b.network"));
        std::fs::write(&a, "").unwrap();
        assert_eq!(recall_from(&file, &a), None);
        remember_in(&file, &b, Path::new("/of b"));
        assert_eq!(recall_from(&file, &b), Some("/of b".into()));
        // By now b is seen to be gone.
        remember_in(&file, &a, Path::new("/of a"));
        assert_eq!(recall_from(&file, &a), Some("/of a".into()));
        assert_eq!(recall_from(&file, &b), None);
        std::fs::remove_dir_all(&place).unwrap();
    }
}
