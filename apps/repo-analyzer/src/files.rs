//! A repository's files: what links them, their folders and their commits.

use da_app::{App, Dataset, list, tall_list, with_commas};
use da_core::history::LinkSpan;
use da_core::repository::Wires;
use da_core::time;
use eframe::egui;

use crate::RepoAnalyzer;
use crate::info::FileInfo;

/// Commits listed for a file.
const MAX_COMMITS: usize = 200;
/// Folders that get their name in the 3D view.
const MAX_FOLDERS: usize = 30;

impl RepoAnalyzer {
    /// What links the files, and the folders they're in.
    pub fn files_section(&mut self, app: &mut App, ui: &mut egui::Ui) {
        let Some((d, files, version)) = files_of(app) else {
            return;
        };
        let system = match files.repository.system.as_str() {
            "" => "No version control",
            system => system,
        };
        let commits = files.repository.commits.len();
        ui.weak(format!("{system}, {} commits", with_commas(commits as u64)));
        let has_commits = commits > 0;

        // Worked out once for each version.
        if self.hidden_pairs.as_ref().is_none_or(|h| h.0 != version) {
            let pairs = files.hidden(version, &d.network().names);
            self.hidden_pairs = Some((version, pairs));
        }
        let mut pair = None;
        let pairs = self.hidden_pairs.as_ref().map_or(&[][..], |h| &h.1);
        if has_commits {
            let title = format!("Hidden pairs ({})", pairs.len());
            egui::CollapsingHeader::new(title)
                .id_salt("hidden pairs")
                .show(ui, |ui| {
                    ui.weak("Neither imports the other, yet commits keep changing both. Click to see them.");
                    list(ui, "hidden pairs", 180.0, |ui| {
                        for hidden in pairs {
                            let [a, b] = hidden.ends.map(|n| &d.network().names[n as usize]);
                            ui.horizontal(|ui| {
                                ui.weak(format!("{:>3}", hidden.times));
                                let [x, y] = hidden.ends;
                                let is_shown = [(x, y), (y, x)].iter().any(|p| {
                                    app.selected() == Some(p.0) && self.commits_with == Some(*p)
                                });
                                if ui
                                    .selectable_label(is_shown, format!("{a} - {b}"))
                                    .clicked()
                                {
                                    pair = Some(hidden.ends);
                                }
                            });
                        }
                    });
                });
        }

        let shown = app.picked_folder().map(String::from);
        let mut clicked = None;
        ui.label("Folders");
        tall_list(ui, "folders", |ui| {
            folder_tree(ui, files, 0, shown.as_deref(), &mut clicked);
        });

        let path = clicked.map(|folder| files.folders[folder].path.clone());
        if let Some([a, b]) = pair {
            app.show_node(a);
            self.commits_with = Some((a, b));
        }
        match path {
            // The first folder is everything.
            Some(_) if clicked == Some(0) => app.pick_folder(None),
            Some(path) => app.pick_folder(Some(&path)),
            None => {}
        }
    }

    /// For a selected file: what it imports, what imports it, what changes together
    /// with it, and its commits. Returns whether it is a file.
    pub fn file_links(&mut self, app: &mut App, ui: &mut egui::Ui, file: u32) -> bool {
        let Some((d, files, now)) = files_of(app) else {
            return false;
        };
        let names = &d.network().names;
        // What was chosen for another file doesn't count.
        let with = self.commits_with.filter(|w| w.0 == file);
        let (mut go, mut with) = (None, with.map(|w| w.1));
        let imports = files
            .repository
            .imports
            .iter()
            .filter(|l| l.span.contains(now));
        let (mut to, mut back) = (Vec::new(), Vec::new());
        for [a, b] in imports.map(|l| l.ends) {
            if a == file {
                to.push(b);
            } else if b == file {
                back.push(a);
            }
        }
        for (title, others) in [("Imports", to), ("Imported by", back)] {
            if others.is_empty() {
                continue;
            }
            egui::CollapsingHeader::new(format!("{title} ({})", others.len()))
                .id_salt(title)
                .default_open(true)
                .show(ui, |ui| {
                    list(ui, title, 130.0, |ui| {
                        for other in others {
                            if ui.link(&names[other as usize]).clicked() {
                                go = Some(other);
                            }
                        }
                    });
                });
        }
        let together = files.together_with(file, now);
        if !together.is_empty() {
            egui::CollapsingHeader::new(format!("Changes together with ({})", together.len()))
                .id_salt("together")
                .default_open(true)
                .show(ui, |ui| {
                    ui.weak("The number is how often. Click it to see those commits.");
                    list(ui, "together", 150.0, |ui| {
                        for (other, times) in together {
                            ui.horizontal(|ui| {
                                let is_chosen = with == Some(other);
                                if ui
                                    .selectable_label(is_chosen, format!("{times:>3}"))
                                    .clicked()
                                {
                                    with = (!is_chosen).then_some(other);
                                }
                                if ui.link(&names[other as usize]).clicked() {
                                    go = Some(other);
                                }
                            });
                        }
                    });
                });
        }
        let commits = files.commits(file, with);
        if !commits.is_empty() || with.is_some() {
            egui::CollapsingHeader::new(format!("Commits ({})", commits.len()))
                .id_salt("commits")
                .default_open(true)
                .show(ui, |ui| {
                    if let Some(other) = with {
                        ui.label(format!("That also changed {}", names[other as usize]));
                        if ui.button("Show all").clicked() {
                            with = None;
                        }
                    }
                    list(ui, "commits", 260.0, |ui| {
                        for commit in commits.iter().take(MAX_COMMITS) {
                            let date = time::format(commit.time);
                            let day = date.split(' ').next().unwrap_or_default();
                            ui.horizontal(|ui| {
                                ui.weak(day);
                                ui.label(&commit.subject);
                            });
                        }
                        if commits.len() > MAX_COMMITS {
                            ui.weak(format!("and {} more", commits.len() - MAX_COMMITS));
                        }
                    });
                });
        }
        self.commits_with = with.map(|other| (file, other));
        if let Some(node) = go {
            app.show_node(node);
        }
        true
    }
}

/// For repositories, what a link between files means.
pub fn wires_choice(app: &mut App, ui: &mut egui::Ui) {
    let Some((_, files, _)) = files_of(app) else {
        return;
    };
    let has_commits = !files.repository.commits.is_empty();
    let now = files.wires;
    let mut chosen = now;
    let word = |wires| match wires {
        Wires::Imports => "imports",
        Wires::Together => "changes together",
    };
    ui.label("Links are");
    ui.add_enabled_ui(!app.busy(), |ui| {
        egui::ComboBox::from_id_salt("links are")
            .selected_text(word(now))
            .width(150.0)
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut chosen, Wires::Imports, word(Wires::Imports))
                    .on_hover_text("From each file to the files it imports, includes or uses");
                ui.add_enabled_ui(has_commits, |ui| {
                    ui.selectable_value(&mut chosen, Wires::Together, word(Wires::Together))
                        .on_hover_text(
                            "Between files that the same commits keep changing. That can be \
                             chance: it doesn't show that one affects the other.",
                        );
                });
            });
    });
    if chosen != now {
        let links = app.dataset_mut().map(|d| use_wires(d, chosen));
        app.replace_links(links.unwrap_or_default());
    }
}

/// Have links stand for something else, and give those links.
pub fn use_wires(d: &mut Dataset, wires: Wires) -> Vec<LinkSpan> {
    let Some(files) = d.extra_mut::<FileInfo>() else {
        return Vec::new();
    };
    files.wires = wires;
    files.repository.wires(wires).to_vec()
}

/// The open network, its files and the version being looked at, if it's a repository.
fn files_of(app: &App) -> Option<(&Dataset, &FileInfo, usize)> {
    let d = app.dataset()?;
    Some((d, d.extra::<FileInfo>()?, d.version()?))
}

/// Draw folders as circles with their names, those that are neither too small nor
/// too large to make sense of. Gives the areas that names took.
pub fn folder_names(app: &App, painter: &egui::Painter, rect: egui::Rect) -> Vec<egui::Rect> {
    let mut taken: Vec<egui::Rect> = Vec::new();
    let Some((_, files, _)) = files_of(app).filter(|f| f.0.is_by_folder()) else {
        return taken;
    };
    let mut seen = Vec::new();
    for (folder, &count) in files.folders.iter().zip(&files.counts).skip(1) {
        // With only one folder in it and nothing else, that one says more.
        let is_shell = folder.files.is_empty() && folder.folders.len() == 1;
        if count == 0 || is_shell {
            continue;
        }
        let Some((at, scale)) = app.on_screen(folder.centre, rect) else {
            continue;
        };
        let radius = folder.radius * scale;
        if radius > 28.0 && radius < rect.size().min_elem() * 0.75 {
            seen.push((radius, at, folder));
        }
    }
    // Rust: floats have no plain order, because of "not a number".
    seen.sort_by(|a, b| b.0.total_cmp(&a.0));
    let font = egui::FontId::monospace(13.0);
    let colour = egui::Color32::from_rgb(170, 190, 220);
    for (radius, centre, folder) in seen.into_iter().take(MAX_FOLDERS) {
        let ring = egui::Stroke::new(1.0, colour.gamma_multiply(0.25));
        painter.circle_stroke(centre, radius, ring);
        let text = painter.layout_no_wrap(format!("{}/", folder.name()), font.clone(), colour);
        let top = centre - egui::vec2(0.0, radius);
        let area = egui::Align2::CENTER_BOTTOM.anchor_size(top, text.size());
        if !rect.contains_rect(area) || taken.iter().any(|t| t.intersects(area)) {
            continue;
        }
        let backing = egui::Color32::from_black_alpha(130);
        painter.rect_filled(area.expand2(egui::vec2(3.0, 0.0)), 3.0, backing);
        painter.galley(area.min, text, colour);
        taken.push(area);
    }
    taken
}

/// A folder and those in it, which can be folded away. A click on a name shows only
/// that folder.
fn folder_tree(
    ui: &mut egui::Ui,
    files: &FileInfo,
    at: usize,
    shown: Option<&str>,
    clicked: &mut Option<usize>,
) {
    let folder = &files.folders[at];
    let count = with_commas(files.counts[at] as u64);
    let is_top = at == 0;
    let name = if is_top { "everything" } else { folder.name() };
    let is_shown = if is_top {
        shown.is_none()
    } else {
        shown == Some(&*folder.path)
    };
    // Those that are gone in this version aren't listed.
    let inside: Vec<usize> = (folder.folders.iter().copied())
        .filter(|&f| files.counts[f] > 0)
        .collect();
    let mut label = |ui: &mut egui::Ui| {
        if ui.selectable_label(is_shown, name).clicked() {
            *clicked = Some(at);
        }
        ui.weak(&count);
    };
    if inside.is_empty() {
        ui.horizontal(|ui| {
            // As wide as the arrow of those that open.
            ui.add_space(ui.spacing().indent);
            label(ui);
        });
        return;
    }
    let id = ui.make_persistent_id(("folder", &folder.path));
    egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, is_top)
        .show_header(ui, label)
        .body(|ui| {
            for folder in inside {
                folder_tree(ui, files, folder, shown, clicked);
            }
        });
}
