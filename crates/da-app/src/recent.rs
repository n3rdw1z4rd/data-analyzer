//! Remembers which files and folders were opened, on this computer only.

use std::path::{Path, PathBuf};

use crate::rescue;

/// How many are kept.
const MOST: usize = 10;

/// Files and folders that were opened, latest first.
pub struct Recent {
    list: Vec<PathBuf>,
    /// Where the list is kept, if anywhere.
    file: Option<PathBuf>,
}

impl Recent {
    /// An app's list as it was left.
    pub fn load(app: &str) -> Self {
        Self::kept_in(rescue::kept(app, "recent.txt"))
    }

    fn kept_in(file: Option<PathBuf>) -> Self {
        let text = file.as_ref().and_then(|f| std::fs::read_to_string(f).ok());
        let lines = text.iter().flat_map(|t| t.lines());
        let list = lines.filter(|l| !l.is_empty()).map(PathBuf::from);
        Self {
            list: list.take(MOST).collect(),
            file,
        }
    }

    pub fn list(&self) -> &[PathBuf] {
        &self.list
    }

    /// Put one at the top.
    pub fn add(&mut self, path: &Path) {
        // The app may start in another folder next time.
        let Ok(path) = std::path::absolute(path) else {
            return;
        };
        // One that doesn't fit on a line of text couldn't be read back.
        if path.to_str().is_none_or(|p| p.contains(['\n', '\r'])) {
            return;
        }
        self.list.retain(|p| *p != path);
        self.list.insert(0, path);
        self.list.truncate(MOST);
        self.keep();
    }

    pub fn clear(&mut self) {
        self.list.clear();
        self.keep();
    }

    /// Write the list down. It's only a convenience, so it's no problem if that fails.
    fn keep(&self) {
        let Some(file) = &self.file else { return };
        let lines = self.list.iter().filter_map(|p| p.to_str());
        let text: String = lines.map(|l| format!("{l}\n")).collect();
        if let Some(folder) = file.parent() {
            let _ = std::fs::create_dir_all(folder);
        }
        let _ = std::fs::write(file, text);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_the_latest_first_without_repeats() {
        let folder = std::env::temp_dir().join(format!("da-recent-{}", std::process::id()));
        let file = Some(folder.join("recent.txt"));
        let mut recent = Recent::kept_in(file.clone());
        assert!(recent.list().is_empty());
        let path = |i: usize| std::path::absolute(format!("file {i}")).unwrap();
        (0..12).for_each(|i| recent.add(&path(i)));
        recent.add(&path(5));
        recent.add(Path::new("two\nlines"));

        let again = Recent::kept_in(file.clone());
        assert_eq!(again.list(), recent.list());
        assert_eq!(again.list().len(), MOST);
        assert_eq!(again.list()[..2], [path(5), path(11)]);

        recent.clear();
        assert!(Recent::kept_in(file).list().is_empty());
        std::fs::remove_dir_all(folder).unwrap();
    }
}
