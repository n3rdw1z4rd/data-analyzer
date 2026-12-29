//! Keeps the session between starts, saved or not, so that the app opens the way it was
//! closed. Unsaved work that another session would take the place of is set aside.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// Where the project was saved, in the file of a session.
pub const FROM: &str = "rescued from";
/// What it was called.
pub const TITLE: &str = "rescued title";
/// The folder that its files are in.
pub const FILES: &str = "rescued files";
/// The file with a Git history that it was read from.
pub const IN_GIT: &str = "rescued in git";

/// The last session, if everything in it was saved.
const SAVED: &str = "session.network";
/// The last session, if something in it wasn't.
const UNSAVED: &str = "unsaved.network";
/// The app's folder for files of its own, and what that was called when the app was
/// data-analyzer.
const FOLDER: &str = "mulapin";
const OLD_FOLDER: &str = "data-analyzer";
/// The folder for unsaved sessions that made room for others.
const ASIDE: &str = "unsaved";

/// A session's file, the way it was when this app read or wrote it.
#[derive(Clone, Debug, PartialEq)]
pub struct Kept {
    pub file: PathBuf,
    /// When it was last written. Another window of the app may write it too.
    at: Option<SystemTime>,
}

impl Kept {
    pub fn new(file: PathBuf) -> Self {
        let at = written(&file);
        Self { file, at }
    }

    /// Whether nobody else has written it since.
    fn is_current(&self) -> bool {
        self.at.is_some() && written(&self.file) == self.at
    }
}

/// An unsaved session that was set aside.
pub struct Aside {
    pub title: String,
    pub file: PathBuf,
    pub at: Option<SystemTime>,
}

/// The folder with all sessions.
pub struct Sessions {
    folder: PathBuf,
}

impl Sessions {
    /// `None` if the system doesn't say where such things go.
    pub fn find() -> Option<Self> {
        let folder = kept("")?;
        Some(Self { folder })
    }

    /// The session to go on with, and whether there's something unsaved in it.
    pub fn last(&self) -> Option<(PathBuf, bool)> {
        let files = [(UNSAVED, true), (SAVED, false)];
        let mut files = files
            .map(|(name, u)| (self.folder.join(name), u))
            .into_iter();
        files.find(|(file, _)| file.exists())
    }

    /// Write a session with `write`, to go on with next time. `ours` is the file that it
    /// was opened from, which isn't needed any more then.
    pub fn keep(
        &self,
        ours: Option<&Kept>,
        is_unsaved: bool,
        write: impl FnOnce(&Path) -> Result<(), String>,
    ) -> Result<Kept, String> {
        std::fs::create_dir_all(&self.folder).map_err(|e| e.to_string())?;
        // What another window left there stays.
        self.set_aside(ours)?;
        let file = self.folder.join(if is_unsaved { UNSAVED } else { SAVED });
        write(&file)?;
        if let Some(ours) = ours.filter(|ours| ours.file != file) {
            discard(ours);
        }
        Ok(Kept::new(file))
    }

    /// Move the last unsaved session out of the way, unless it's `ours`. Returns what it's
    /// called.
    pub fn set_aside(&self, ours: Option<&Kept>) -> Result<Option<String>, String> {
        let file = self.folder.join(UNSAVED);
        if !file.exists() || ours.is_some_and(|o| o.file == file && o.is_current()) {
            return Ok(None);
        }
        let view = da_io::project::settings(&file).unwrap_or_default();
        let title = file_name(view.get(TITLE).map_or("", String::as_str));
        let folder = self.folder.join(ASIDE);
        std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
        // Never in place of another.
        let mut names = (1..).map(|n| match n {
            1 => title.clone(),
            n => format!("{title} {n}"),
        });
        let to = |name: &String| folder.join(format!("{name}.network"));
        let name = names.find(|name| !to(name).exists()).unwrap_or_default();
        std::fs::rename(&file, to(&name)).map_err(|e| e.to_string())?;
        Ok(Some(name))
    }

    /// Unsaved sessions that were set aside, latest first.
    pub fn aside(&self) -> Vec<Aside> {
        let files = std::fs::read_dir(self.folder.join(ASIDE));
        let files = files.into_iter().flatten().flatten().map(|f| f.path());
        let mut all: Vec<_> = files
            .filter(|file| file.extension().is_some_and(|e| e == "network"))
            .map(|file| Aside {
                title: file
                    .file_stem()
                    .map_or(String::new(), |s| s.to_string_lossy().into_owned()),
                at: written(&file),
                file,
            })
            .collect();
        all.sort_by(|a, b| b.at.cmp(&a.at).then_with(|| a.title.cmp(&b.title)));
        all
    }
}

/// When a file was last written.
fn written(file: &Path) -> Option<SystemTime> {
    std::fs::metadata(file).and_then(|m| m.modified()).ok()
}

/// Whether `file` was written after `other`. No, if either isn't there.
pub fn is_newer(file: &Path, other: &Path) -> bool {
    matches!((written(file), written(other)), (Some(a), Some(b)) if a > b)
}

/// Delete a session, unless someone else has written it since.
pub fn discard(kept: &Kept) {
    if kept.is_current() {
        // It's fine if that fails: then it's offered once more.
        let _ = std::fs::remove_file(&kept.file);
    }
}

/// Rename a session that can't be opened, so that the next start doesn't try again.
/// Returns where it is.
pub fn put_away(file: &Path) -> PathBuf {
    let to = file.with_extension("unreadable");
    match std::fs::rename(file, &to) {
        Ok(()) => to,
        Err(_) => file.to_path_buf(),
    }
}

/// A title that any system takes as the name of a file.
fn file_name(title: &str) -> String {
    let plain = |c: char| c.is_alphanumeric() || " -_".contains(c);
    let name: String = title
        .chars()
        .map(|c| if plain(c) { c } else { '-' })
        .take(60)
        .collect();
    match name.trim() {
        "" => "Untitled".into(),
        name => name.into(),
    }
}

/// Where a file of the app's own goes, by its name.
pub fn kept(name: &str) -> Option<PathBuf> {
    let folder = folder(|name| std::env::var_os(name))?;
    Some(folder.join(FOLDER).join(name))
}

/// Take over what the app kept under its old name: the last session, unsaved ones, and
/// which files were opened. Does nothing after the first time.
pub fn move_in() {
    if let Some(folder) = folder(|name| std::env::var_os(name)) {
        move_in_at(&folder);
    }
}

fn move_in_at(folder: &Path) {
    let (old, new) = (folder.join(OLD_FOLDER), folder.join(FOLDER));
    if old.is_dir()
        && !new.exists()
        && let Err(e) = std::fs::rename(&old, &new)
    {
        // Nothing is lost: it's still there, and the next start tries again.
        eprintln!("can't move {} to {}: {e}", old.display(), new.display());
    }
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
    in_git: Option<&Path>,
) {
    view.insert(TITLE.into(), title.into());
    // A path that isn't proper text is left out; then saving asks where.
    if let Some(path) = saved_at.and_then(Path::to_str) {
        view.insert(FROM.into(), path.into());
    }
    if let Some(path) = files.and_then(Path::to_str) {
        view.insert(FILES.into(), path.into());
    }
    if let Some(path) = in_git.and_then(Path::to_str) {
        view.insert(IN_GIT.into(), path.into());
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

    /// A folder for one test, empty at first.
    fn sessions(name: &str) -> Sessions {
        let folder = std::env::temp_dir().join(format!("da-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        Sessions { folder }
    }

    /// Writes a word in place of a network.
    fn word(word: &str) -> impl FnOnce(&Path) -> Result<(), String> {
        move |file| std::fs::write(file, word).map_err(|e| e.to_string())
    }

    fn read(file: &Path) -> String {
        std::fs::read_to_string(file).unwrap()
    }

    #[test]
    fn goes_on_with_the_last_session() {
        let s = sessions("last");
        assert!(s.last().is_none());
        let first = s.keep(None, false, word("one")).unwrap();
        assert_eq!(s.last(), Some((first.file.clone(), false)));
        // It was opened again and changed. Only the changed one is left.
        let second = s.keep(Some(&first), true, word("two")).unwrap();
        assert_eq!(s.last(), Some((second.file.clone(), true)));
        assert!(!first.file.exists());
        // Changed some more.
        let third = s.keep(Some(&second), true, word("three")).unwrap();
        assert_eq!(read(&third.file), "three");
        assert!(s.aside().is_empty());
        // Then it was saved.
        discard(&third);
        assert!(s.last().is_none());
        std::fs::remove_dir_all(s.folder).unwrap();
    }

    #[test]
    fn never_replaces_unsaved_work_of_another_session() {
        let s = sessions("aside");
        s.keep(None, true, word("one")).unwrap();
        // Two others come and go, opened from files of their own.
        s.keep(None, true, word("two")).unwrap();
        s.keep(None, false, word("three")).unwrap();
        let aside = s.aside();
        let mut words: Vec<_> = aside.iter().map(|a| read(&a.file)).collect();
        words.sort();
        assert_eq!(words, ["one", "two"]);
        let mut titles: Vec<_> = aside.iter().map(|a| a.title.as_str()).collect();
        titles.sort();
        assert_eq!(titles, ["Untitled", "Untitled 2"]);
        assert!(s.last().is_some_and(|(_, is_unsaved)| !is_unsaved));
        // Going on with one of them takes it off the list.
        let one = aside.iter().find(|a| read(&a.file) == "one").unwrap();
        let one = Kept::new(one.file.clone());
        s.keep(Some(&one), true, word("one, later")).unwrap();
        assert_eq!(s.aside().len(), 1);
        assert_eq!(read(&s.last().unwrap().0), "one, later");
        std::fs::remove_dir_all(s.folder).unwrap();
    }

    #[test]
    fn leaves_what_another_window_wrote() {
        let s = sessions("windows");
        let mut ours = s.keep(None, true, word("ours")).unwrap();
        // As if it had been written at another time.
        ours.at = Some(SystemTime::UNIX_EPOCH);
        discard(&ours);
        assert!(ours.file.exists());
        s.keep(Some(&ours), true, word("later")).unwrap();
        assert_eq!(read(&s.aside()[0].file), "ours");
        std::fs::remove_dir_all(s.folder).unwrap();
    }

    #[test]
    fn takes_over_what_the_old_name_kept() {
        let s = sessions("renamed");
        let (old, new) = (s.folder.join(OLD_FOLDER), s.folder.join(FOLDER));
        std::fs::create_dir_all(old.join(ASIDE)).unwrap();
        std::fs::write(old.join(UNSAVED), "work").unwrap();
        move_in_at(&s.folder);
        assert_eq!(read(&new.join(UNSAVED)), "work");
        assert!(new.join(ASIDE).is_dir() && !old.exists());
        // An old version of the app was used again. What's in the new folder stays.
        std::fs::create_dir_all(&old).unwrap();
        std::fs::write(old.join(UNSAVED), "other work").unwrap();
        move_in_at(&s.folder);
        assert_eq!(read(&new.join(UNSAVED)), "work");
        assert_eq!(read(&old.join(UNSAVED)), "other work");
        std::fs::remove_dir_all(s.folder).unwrap();
    }

    #[test]
    fn makes_file_names_of_titles() {
        assert_eq!(file_name("a/b: c?"), "a-b- c-");
        assert_eq!(file_name("  "), "Untitled");
        assert_eq!(file_name(&"é".repeat(200)).chars().count(), 60);
    }
}
