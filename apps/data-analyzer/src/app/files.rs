//! A repository's files: what links them, their folders and their commits.

use da_core::repository::Wires;
use da_core::time;
use eframe::egui;
use glam::{Vec2, Vec3};

use super::App;
use super::panel;
use super::rule::with_commas;
use crate::repository::FileInfo;
use crate::table::Only;

/// Commits listed for a file.
const MAX_COMMITS: usize = 200;
/// Folders that get their name in the 3D view.
const MAX_FOLDERS: usize = 30;

impl App {
    /// What links the files, and the folders they're in.
    pub(super) fn files_section(&mut self, ui: &mut egui::Ui) {
        let Some(d) = &self.dataset else { return };
        let (Some(files), Some(versions)) = (&d.files, &d.versions) else {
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
        if self
            .hidden_pairs
            .as_ref()
            .is_none_or(|h| h.0 != versions.now)
        {
            let pairs = files.hidden(versions.now, &d.network.names);
            self.hidden_pairs = Some((versions.now, pairs));
        }
        let mut pair = None;
        let pairs = self.hidden_pairs.as_ref().map_or(&[][..], |h| &h.1);
        if has_commits {
            let title = format!("Hidden pairs ({})", pairs.len());
            egui::CollapsingHeader::new(title)
                .id_salt("hidden pairs")
                .show(ui, |ui| {
                    ui.weak("Neither imports the other, yet commits keep changing both. Click to see them.");
                    panel::list(ui, "hidden pairs", 180.0, |ui| {
                        for hidden in pairs {
                            let [a, b] = hidden.ends.map(|n| &d.network.names[n as usize]);
                            ui.horizontal(|ui| {
                                ui.weak(format!("{:>3}", hidden.times));
                                let [x, y] = hidden.ends;
                                let is_shown = [(x, y), (y, x)].iter().any(|p| {
                                    (self.selected, self.commits_with) == (Some(p.0), Some(p.1))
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

        let only = self.table.as_ref().and_then(|t| t.only.as_ref());
        let shown = match only {
            Some(Only::Folder(path, _)) => Some(path.clone()),
            _ => None,
        };
        let mut clicked = None;
        ui.label("Folders");
        panel::tall_list(ui, "folders", |ui| {
            folder_tree(ui, files, 0, shown.as_deref(), &mut clicked);
        });

        if let Some([a, b]) = pair {
            self.go_to(a);
            self.commits_with = Some(b);
        }
        if let Some(folder) = clicked {
            self.show_folder(folder, shown.as_deref());
        }
    }

    /// For repositories, what a link between files means.
    pub(super) fn wires_choice(&mut self, ui: &mut egui::Ui) {
        let Some(files) = self.dataset.as_ref().and_then(|d| d.files.as_ref()) else {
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
        ui.add_enabled_ui(!self.busy(), |ui| {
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
            self.set_wires(chosen);
        }
    }

    /// Show only one folder, or everything if it was that already.
    fn show_folder(&mut self, folder: usize, shown: Option<&str>) {
        let Some(d) = &self.dataset else { return };
        let Some(files) = &d.files else { return };
        let chosen = &files.folders[folder];
        if folder == 0 || shown == Some(&*chosen.path) {
            self.show_only(None);
            return;
        }
        let mut inside = vec![false; d.network.names.len()];
        let mut waiting = vec![folder];
        while let Some(i) = waiting.pop() {
            let folder = &files.folders[i];
            folder.files.iter().for_each(|&n| inside[n as usize] = true);
            waiting.extend(&folder.folders);
        }
        self.show_only(Some(Only::Folder(chosen.path.clone(), inside)));
    }

    /// Link files by something else.
    fn set_wires(&mut self, wires: Wires) {
        // Whatever is being looked for is about the links there were.
        self.finding.stop();
        // So is what a node needs.
        self.show_only(None);
        let Some(d) = &mut self.dataset else { return };
        d.set_wires(wires);
        self.settings.link_opacity = d.link_opacity();
        self.version_changed();
    }

    /// For a selected file: what it imports, what imports it, what changes together
    /// with it, and its commits.
    pub(super) fn file_links(&mut self, ui: &mut egui::Ui, file: u32) {
        let Some(d) = &self.dataset else { return };
        let (Some(files), Some(versions)) = (&d.files, &d.versions) else {
            return;
        };
        let names = &d.network.names;
        let now = versions.now;
        let (mut go, mut with) = (None, self.commits_with);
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
                    panel::list(ui, title, 130.0, |ui| {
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
                    panel::list(ui, "together", 150.0, |ui| {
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
                    panel::list(ui, "commits", 260.0, |ui| {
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
        self.commits_with = with;
        if let Some(node) = go {
            self.go_to(node);
            if let Some(table) = &mut self.table {
                table.scroll_to(node);
            }
        }
    }

    /// Draw folders as circles with their names, those that are neither too small nor
    /// too large to make sense of. Gives the areas that names took.
    pub(super) fn folder_names(
        &self,
        painter: &egui::Painter,
        rect: egui::Rect,
    ) -> Vec<egui::Rect> {
        let mut taken: Vec<egui::Rect> = Vec::new();
        let Some(d) = &self.dataset else { return taken };
        let Some(files) = &d.files else { return taken };
        let size = Vec2::new(rect.width(), rect.height());
        let mut seen = Vec::new();
        for (folder, &count) in d.shown_folders().iter().zip(&files.counts).skip(1) {
            // With only one folder in it and nothing else, that one says more.
            let is_shell = folder.files.is_empty() && folder.folders.len() == 1;
            if count == 0 || is_shell {
                continue;
            }
            let place = self.camera.to_screen(Vec3::from(folder.centre), size);
            let Some((at, scale)) = place else { continue };
            let radius = folder.radius * scale;
            if radius > 28.0 && radius < size.min_element() * 0.75 {
                seen.push((radius, rect.min + egui::vec2(at.x, at.y), folder));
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
