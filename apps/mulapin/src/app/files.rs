//! A repository's files: what links them, their folders and their commits.

use da_analysis::linking::Linker;
use da_core::{language, time};
use eframe::egui;
use glam::Vec2;

use super::App;
use super::analyses::Listed;
use super::looks::{Controls, Wish};
use super::panel;
use super::words::with_commas;
use crate::repository::FileInfo;

/// How large the list of folders is in its tool.
const LIST: egui::Vec2 = egui::vec2(330.0, 190.0);
/// Commits listed for a file.
const MAX_COMMITS: usize = 200;
/// Folders that get their name in the 3D view.
const MAX_FOLDERS: usize = 30;

/// What the tool with folders shows.
pub(super) struct FolderTool {
    /// Where it's all from.
    about: String,
    /// How many files of each folder aren't filtered out.
    passing: Vec<u32>,
    /// How many pairs of files change together without an import. `None` without commits.
    pairs: Option<usize>,
}

impl Controls<'_> {
    /// Move the list this is in, if the mouse is over it. Tools would move otherwise.
    pub fn scroll_list(&self, ui: &egui::Ui) {
        if ui.rect_contains_pointer(ui.clip_rect()) {
            ui.scroll_with_delta(self.scrolled);
        }
    }

    /// Choosing a folder to see only that. `chosen` is its path, or empty for everything.
    pub fn folders(&mut self, ui: &mut egui::Ui, chosen: &mut String) {
        let (Some(files), Some(about)) = (&self.dataset.files, &self.folders) else {
            ui.weak("Only for a repository or folder");
            return;
        };
        ui.horizontal(|ui| {
            ui.weak(&about.about);
            let hint =
                "Files that commits keep changing together, though neither imports the other";
            if let Some(count) = about.pairs
                && ui
                    .small_button(format!("Hidden pairs ({count})"))
                    .on_hover_text(hint)
                    .clicked()
            {
                self.wish = Some(Wish::List(Listed::HiddenPairs));
            }
        });
        let mut clicked = None;
        let shown = Some(chosen.as_str()).filter(|path| !path.is_empty());
        let list = egui::ScrollArea::both()
            .id_salt("folders")
            .max_height(LIST.y)
            // Or it would shrink, as tools have no height to begin with.
            .min_scrolled_height(LIST.y)
            .max_width(LIST.x)
            .auto_shrink(false)
            .show(ui, |ui| {
                self.scroll_list(ui);
                folder_tree(ui, files, 0, &about.passing, shown, &mut clicked);
            });
        self.lists.push(list.inner_rect);
        if let Some(folder) = clicked {
            let path = &files.folders[folder].path;
            // The first is everything, and so is the same one again.
            if folder == 0 || chosen == path {
                chosen.clear();
            } else {
                chosen.clone_from(path);
            }
        }
    }
}

impl App {
    /// What the tool with folders shows, if there are any.
    pub(super) fn folder_tool(&mut self) -> Option<FolderTool> {
        self.find_hidden_pairs();
        let d = self.dataset.as_ref()?;
        let files = d.files.as_ref()?;
        let commits = files.repository.commits.len();
        let about = match files.system() {
            None => "As they are on the disk".into(),
            Some(system) => format!("{system}, {} commits", with_commas(commits as u64)),
        };
        let pairs = self.hidden_pairs.as_ref().map(|h| h.1.len());
        Some(FolderTool {
            about,
            passing: files.count_in_folders(|n| !d.absent[n as usize] && self.stands_out(n)),
            pairs: pairs.filter(|_| commits > 0),
        })
    }

    /// Look for files that change together without an import, once for each version.
    fn find_hidden_pairs(&mut self) {
        let Some(d) = &self.dataset else { return };
        let (Some(files), Some(versions)) = (&d.files, &d.versions) else {
            return;
        };
        let now = versions.now;
        if self.hidden_pairs.as_ref().is_none_or(|h| h.0 != now) {
            let pairs = files.hidden(now, &d.network.names);
            self.hidden_pairs = Some((now, pairs));
        }
    }

    /// Those files, to click on.
    pub(super) fn pairs_list(&mut self, ui: &mut egui::Ui) {
        let Some(d) = &self.dataset else { return };
        let mut pair = None;
        let pairs = self.hidden_pairs.as_ref().map_or(&[][..], |h| &h.1);
        ui.weak("Neither imports the other, yet commits keep changing both. Click to see them.");
        panel::list(ui, "hidden pairs", ui.available_height(), |ui| {
            for hidden in pairs {
                let [a, b] = hidden.ends.map(|n| &d.network.names[n as usize]);
                ui.horizontal(|ui| {
                    ui.weak(format!("{:>3}", hidden.times));
                    let [x, y] = hidden.ends;
                    let shown = (self.selected, self.commits_with);
                    let is_shown = [(x, y), (y, x)]
                        .iter()
                        .any(|p| shown == (Some(p.0), Some(p.1)));
                    let is_left = hidden.ends.iter().all(|&n| self.stands_out(n));
                    let title = panel::line(format!("{a} - {b}"), is_left);
                    if ui.selectable_label(is_shown, title).clicked() {
                        pair = Some(hidden.ends);
                    }
                });
            }
        });
        if let Some([a, b]) = pair {
            self.go_to(a);
            self.commits_with = Some(b);
        }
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
        // Those are links, and links come from tools.
        let is_linked = |file: u32| {
            d.parts.iter().any(|p| match &p.making.linker {
                Linker::Imports => true,
                Linker::Code(name) => {
                    language::name_of(&names[file as usize]).is_some_and(|found| found == name)
                }
                _ => false,
            })
        };
        let imports = files.repository.imports.iter();
        let imports = imports.filter(|l| l.span.contains(now) && is_linked(l.ends[0]));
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

    /// Where a folder's circle is on screen, and its radius.
    pub(super) fn ring(&self, folder: usize, rect: egui::Rect) -> Option<(egui::Pos2, f32)> {
        let (center, radius) = self.dataset.as_ref()?.ball(folder)?;
        let size = Vec2::new(rect.width(), rect.height());
        let (at, scale) = self.camera.to_screen(center, size)?;
        Some((rect.min + egui::vec2(at.x, at.y), radius * scale))
    }

    /// Draw folders as circles with their names, those that are neither too small nor
    /// too large to make sense of, and the selected one. Those of which a filter leaves
    /// nothing are faded like their files. Gives the areas that names took, to click on.
    pub(super) fn folder_names(
        &self,
        painter: &egui::Painter,
        rect: egui::Rect,
    ) -> Vec<(egui::Rect, usize)> {
        let mut taken: Vec<(egui::Rect, usize)> = Vec::new();
        let Some(d) = &self.dataset else { return taken };
        let Some(files) = &d.files else { return taken };
        if d.shown_folders().is_empty() {
            return taken;
        }
        let selected = self.container.as_ref().map(|c| c.folder);
        let shown = files.count_in_folders(|n| d.is_shown(n));
        let bright = files.count_in_folders(|n| d.is_shown(n) && self.stands_out(n));
        let largest = rect.size().min_elem() * 0.75;
        let mut seen = Vec::new();
        for (i, folder) in files.folders.iter().enumerate().skip(1) {
            // With only one folder in it and nothing else, that one says more.
            let is_shell = folder.files.is_empty() && folder.folders.len() == 1;
            let is_selected = selected == Some(i);
            if shown[i] == 0 || (is_shell && !is_selected) {
                continue;
            }
            let Some((center, radius)) = self.ring(i, rect) else {
                continue;
            };
            if is_selected || (radius > 28.0 && radius < largest) {
                seen.push((radius, center, i));
            }
        }
        // The selected one first, so it always gets its name, then those that stand out.
        // Rust: floats have no plain order, because of "not a number".
        seen.sort_by(|a, b| {
            let rank = |f: usize| (selected != Some(f), bright[f] == 0);
            rank(a.2).cmp(&rank(b.2)).then(b.0.total_cmp(&a.0))
        });
        let font = egui::FontId::monospace(13.0);
        for (radius, center, i) in seen.into_iter().take(MAX_FOLDERS) {
            let (is_selected, is_hovered) = (selected == Some(i), self.hovered_folder == Some(i));
            let color = match bright[i] {
                _ if is_selected => egui::Color32::WHITE,
                0 => egui::Color32::from_gray(95),
                _ => egui::Color32::from_rgb(170, 190, 220),
            };
            let (width, strength) = match (is_selected, is_hovered) {
                (true, _) => (2.0, 0.9),
                (_, true) => (1.5, 0.7),
                _ => (1.0, 0.25),
            };
            let ring = egui::Stroke::new(width, color.gamma_multiply(strength));
            painter.circle_stroke(center, radius, ring);
            let name = format!("{}/", files.folders[i].name());
            let text = painter.layout_no_wrap(name, font.clone(), color);
            let top = center - egui::vec2(0.0, radius);
            let area = egui::Align2::CENTER_BOTTOM.anchor_size(top, text.size());
            let area = area.expand2(egui::vec2(3.0, 0.0));
            if !rect.contains_rect(area) || taken.iter().any(|(t, _)| t.intersects(area)) {
                continue;
            }
            let backing = match is_hovered {
                true => painter.ctx().global_style().visuals.selection.bg_fill,
                false => egui::Color32::from_black_alpha(130),
            };
            painter.rect_filled(area, 3.0, backing);
            painter.galley(area.min + egui::vec2(3.0, 0.0), text, color);
            taken.push((area, i));
        }
        taken
    }
}

/// A folder and those in it, which can be folded away. A click on a name shows only
/// that folder. `passing` says how many files of each folder aren't filtered out.
fn folder_tree(
    ui: &mut egui::Ui,
    files: &FileInfo,
    at: usize,
    passing: &[u32],
    shown: Option<&str>,
    clicked: &mut Option<usize>,
) {
    let folder = &files.folders[at];
    let (left, all) = (passing[at], files.counts[at]);
    let count = match left == all {
        true => with_commas(all as u64),
        false => format!(
            "{} of {}",
            with_commas(left as u64),
            with_commas(all as u64)
        ),
    };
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
        let name = panel::line(name, left > 0);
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
                folder_tree(ui, files, folder, passing, shown, clicked);
            }
        });
}
