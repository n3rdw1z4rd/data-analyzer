//! Tools that read the history of the open folder, from Git or another system.

use da_analysis::filter::Step;
use da_repo::SYSTEMS;
use eframe::egui;

use super::App;
use super::looks::{Controls, Wish};
use super::words::count_of;
use crate::dataset::{Again, Dataset, Source};

/// The only system that a single file's versions are read from.
pub(super) const GIT: &str = "Git";

/// What the tool for a system is called.
pub(super) fn title(system: &str) -> &'static str {
    let known = SYSTEMS.iter().find(|name| **name == system);
    known.copied().unwrap_or("History")
}

/// Whether there's a history that could be read, and isn't yet.
pub(super) fn can_load(d: &Dataset) -> bool {
    match &d.files {
        Some(files) => files.system().is_none() && files.control.is_some(),
        None => d.in_git.is_some() && d.versions.is_none(),
    }
}

impl Controls<'_> {
    /// What a history says, or why it can't be read.
    pub fn history(&mut self, ui: &mut egui::Ui, system: &str) {
        let Some(files) = &self.dataset.files else {
            self.versions_of_file(ui);
            return;
        };
        if files.system() == Some(system) {
            let repository = &files.repository;
            ui.label(count_of(repository.commits.len(), "commit"));
            if let [first, .., last] = &repository.commits[..] {
                let day = |time| da_core::time::format(time)[..10].to_string();
                ui.weak(format!("{} to {}", day(first.time), day(last.time)));
            }
        } else if files.control.is_none_or(|c| c.system != system) {
            ui.weak(format!("This folder isn't under {system}"));
        } else if files.source.is_none() {
            ui.weak("Where are these files?");
            if ui.button("Choose Folder").clicked() {
                self.wish = Some(Wish::ChooseSource);
            }
        } else if self.busy {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.weak("Reading the history");
            });
        } else if self.refused {
            ui.colored_label(ui.visuals().warn_fg_color, "It couldn't be read");
            if ui.button("Try Again").clicked() {
                self.wish = Some(Wish::TryAgain);
            }
        }
    }
}

impl Controls<'_> {
    /// The versions of a single file, or a button to read them.
    fn versions_of_file(&mut self, ui: &mut egui::Ui) {
        let d = self.dataset;
        if let Some(versions) = &d.versions {
            ui.label(count_of(versions.count(), "version"));
            let all = &versions.history.versions;
            if let (Some(first), Some(last)) = (
                all.iter().find_map(|v| v.time),
                all.iter().rev().find_map(|v| v.time),
            ) {
                let day = |time| da_core::time::format(time)[..10].to_string();
                ui.weak(format!("{} to {}", day(first), day(last)));
            }
        } else if can_load(d) {
            let hint = "Reads every version of this file from its Git repository, and opens \
                        them instead. That begins a new session.";
            let button = ui.add_enabled(!self.busy, egui::Button::new("Load Its History"));
            if button.on_hover_text(hint).clicked() {
                self.wish = Some(Wish::LoadVersions);
            }
        } else {
            ui.weak("Only for a folder or file in a repository");
        }
    }
}

/// What **Add** offers for a single file in a Git repository.
pub(super) fn offers(d: &Dataset) -> Vec<Step> {
    match &d.files {
        Some(files) => files.offers(),
        None if d.in_git.is_some() => vec![Step::History(GIT.into())],
        None => Vec::new(),
    }
}

impl App {
    /// Load earlier versions of what's open. For a folder, that takes a tool.
    pub(super) fn load_history(&mut self, ctx: &egui::Context) {
        let Some(d) = self.dataset.as_ref().filter(|d| can_load(d)) else {
            return;
        };
        if let Some(control) = d.files.as_ref().and_then(|f| f.control) {
            let step = Step::History(control.system.into());
            if self.tools.turn_on(&step) {
                // It was there already, just switched off.
            } else if self.tools.has_step(&step) {
                self.message = Some(format!("Lead a wire into the {} tool", control.system));
            } else {
                self.tools.add_first(step);
            }
        } else {
            self.load_versions(ctx);
        }
    }

    /// Read every version of the open file from its Git repository.
    pub(super) fn load_versions(&mut self, ctx: &egui::Context) {
        let Some(d) = self.dataset.as_ref().filter(|d| can_load(d)) else {
            return;
        };
        if let Some(path) = d.in_git.clone() {
            let choice = d.table_choice();
            self.forget_git_tool();
            self.load(ctx, Source::Git(path, choice));
        }
    }

    /// Read the folder again if tools ask for its history and it isn't there, or the other
    /// way around.
    pub(super) fn refresh_history(&mut self, ctx: &egui::Context) {
        // A wire that's being moved comes loose for a moment.
        if self.busy() || self.linking.is_busy() || ctx.egui_is_using_pointer() {
            return;
        }
        let (Some(d), Some(wanted)) = (&self.dataset, &self.linking.histories) else {
            return;
        };
        let Some(files) = &d.files else { return };
        let Some(control) = files.control else { return };
        let is_wanted = wanted.iter().any(|system| system == control.system);
        if is_wanted == files.system().is_some() {
            self.history_refused = false;
            return;
        }
        let Some(folder) = files.source.clone() else {
            return;
        };
        // Without its history, there'd be nothing to see.
        if self.history_refused || (!is_wanted && control.is_bare) {
            return;
        }
        let again = Again {
            folder,
            with_history: is_wanted,
            title: d.title.clone(),
            saved_at: d.saved_at.clone(),
            rescued: d.rescued,
            view: self.view_to_save(),
        };
        self.finding.stop();
        self.start_loading(ctx, Source::Again(Box::new(again)));
    }
}
