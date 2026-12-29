//! Tools that read the history of the open folder, from Git or another system.

use da_analysis::filter::Step;
use da_repo::SYSTEMS;
use eframe::egui;

use super::App;
use super::looks::{Controls, Wish};
use super::words::count_of;
use crate::dataset::{Again, Dataset, Source};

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
            ui.weak("Only for a repository or folder");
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

    /// A button to load what came before, if there's something.
    pub fn earlier(&mut self, ui: &mut egui::Ui) {
        let d = self.dataset;
        if !can_load(d) {
            return;
        }
        let control = d.files.as_ref().and_then(|f| f.control);
        let (title, hint) = match control {
            Some(control) => (
                format!("Add {}", control.system),
                format!(
                    "Shows only the files that {} keeps, with who changed them and when",
                    control.system
                ),
            ),
            None => (
                "Load its history".into(),
                "Reads every version of this file from its Git repository".into(),
            ),
        };
        let button = ui.add_enabled(!self.busy, egui::Button::new(title));
        if button.on_hover_text(hint).clicked() {
            self.wish = Some(Wish::LoadHistory);
        }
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
            if self.tools.has_step(&step) {
                self.message = Some(format!("Lead a wire into the {} tool", control.system));
            } else {
                self.tools.add_first(step);
            }
        } else if let Some(path) = d.in_git.clone() {
            let choice = d.table_choice();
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
