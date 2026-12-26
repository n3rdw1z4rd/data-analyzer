//! repo-analyzer: explore codebases and their history in 3D.
//!
//! The window and the tools that suit any network are in `da_app`. Reading
//! repositories is in `da_repo`. What this app does with them is here.

mod files;
mod info;

use std::path::Path;

use da_app::{About, App, Code, Extra, Opened, Product, View};
use da_core::repository::Wires;
use da_core::{Network, Repository};
use eframe::egui;

use crate::info::{FileInfo, Hidden};

/// What the window remembers for this app between frames.
#[derive(Default)]
struct RepoAnalyzer {
    /// Show only the commits that changed the selected file, which is the first of
    /// these, and the second as well.
    commits_with: Option<(u32, u32)>,
    /// Pairs of files that change together without an import, and the version
    /// they're for.
    hidden_pairs: Option<(usize, Vec<Hidden>)>,
}

static ABOUT: About = About {
    name: "repo-analyzer",
    summary: "explore codebases and their history in 3D",
    tables: false,
    code: Some(Code { read, restore }),
};

/// Read a repository, or a folder without version control.
fn read(path: &Path) -> Result<Opened, String> {
    let found = da_repo::read(path)?;
    let files = FileInfo::new(found.repository, &found.history.names);
    Ok(Opened {
        extra: Box::new(files),
        history: found.history,
        notes: found.notes,
    })
}

/// Get a repository from a project file ready to show.
fn restore(repository: Repository, network: &Network, view: &View) -> Box<dyn Extra> {
    let mut files = FileInfo::new(repository, &network.names);
    if view.get("wires").is_some_and(|w| w == "together") {
        files.wires = Wires::Together;
    }
    Box::new(files)
}

impl Product for RepoAnalyzer {
    fn about(&self) -> &'static About {
        &ABOUT
    }

    fn opened(&mut self) {
        *self = Self::default();
    }

    fn bar(&mut self, app: &mut App, ui: &mut egui::Ui) {
        files::wires_choice(app, ui);
    }

    fn tool(&mut self, app: &mut App, ui: &mut egui::Ui) {
        self.files_section(app, ui);
    }

    fn selection(&mut self, app: &mut App, ui: &mut egui::Ui, node: u32) -> bool {
        self.file_links(app, ui, node)
    }

    fn draw(&self, app: &App, painter: &egui::Painter, view: egui::Rect) -> Vec<egui::Rect> {
        files::folder_names(app, painter, view)
    }
}

fn main() -> eframe::Result {
    da_app::run(Box::<RepoAnalyzer>::default())
}

#[cfg(test)]
mod tests {
    use da_app::Dataset;

    use super::*;

    #[test]
    fn a_folder_opens_with_its_files_and_comes_back() {
        let folder = std::env::temp_dir().join(format!("da-files-{}", std::process::id()));
        std::fs::create_dir_all(folder.join("code/src")).unwrap();
        let write = |name: &str, text: &str| std::fs::write(folder.join(name), text).unwrap();
        write(
            "code/src/main.c",
            "#include \"util.h\"\n#include \"more.h\"\n",
        );
        write("code/src/util.h", "");
        write("code/more.h", "");
        let mut d = Dataset::open(&folder.join("code"), &ABOUT).unwrap();
        assert_eq!((d.title(), d.network().names.len()), ("code", 3));
        assert_eq!(d.network().graph.links().len(), 2);
        assert!(d.is_by_folder());
        assert_eq!(d.extra::<FileInfo>().unwrap().counts, [3, 2]);
        assert_eq!(d.directed_links(), 2);

        // Without commits nothing changed together.
        let together = files::use_wires(&mut d, Wires::Together);
        d.replace_links(together);
        assert_eq!(
            (d.network().graph.links().len(), d.directed_links()),
            (0, 0)
        );

        let path = folder.join("saved.network");
        let mut view = View::from([("arrangement".to_string(), "folders".to_string())]);
        d.describe_extra(&mut view);
        d.save(&path, &view).unwrap();
        let again = Dataset::open(&path, &ABOUT).unwrap();
        assert_eq!(again.extra::<FileInfo>().unwrap().wires, Wires::Together);
        assert_eq!(again.extra::<FileInfo>().unwrap().counts, [3, 2]);
        assert_eq!(again.places(), d.places());
        assert!(again.is_by_folder());

        // Another app says where it belongs, for the folder and for the project.
        static TABLES: About = About {
            name: "data-analyzer",
            summary: "",
            tables: true,
            code: None,
        };
        for path in [path, folder.join("code")] {
            let error = Dataset::open(&path, &TABLES).err().unwrap();
            assert!(error.contains("repo-analyzer"), "{error}");
        }
        // And this one does the same for tables.
        write("t.csv", "source,target\na,b\n");
        let error = Dataset::open(&folder.join("t.csv"), &ABOUT).err().unwrap();
        assert!(error.contains("data-analyzer"), "{error}");
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
