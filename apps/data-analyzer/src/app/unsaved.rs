//! Noticing changes that aren't saved: a reminder at the bottom, a question before
//! they'd be lost, and a last resort when there's no way to ask.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use eframe::egui;

use super::App;
use crate::dataset::Source;
use crate::rescue;

/// Look for changes this often at most.
const LOOK_EVERY: Duration = Duration::from_secs(1);
/// What a project keeps that's only about where someone is looking, or how they like
/// the app. Nobody would miss it.
const PASSING: [&str; 8] = [
    "camera",
    "selected",
    "selected folder",
    "selected nodes",
    "version",
    "time at",
    "names",
    "frame selection",
];

/// Knows how things were when they were opened or saved.
#[derive(Default)]
pub(super) struct Unsaved {
    /// As they are in the file.
    saved: BTreeMap<String, String>,
    /// As they are in the file that's being written.
    pub saving: BTreeMap<String, String>,
    /// Something changed since, when that was last looked at.
    pub found: bool,
    looked: Option<Instant>,
    /// What the window is called.
    title: String,
}

/// What to do once unsaved changes are dealt with.
pub(super) enum Leaving {
    /// Show another network.
    Open(Source),
    /// Close the app.
    Quit,
}

/// Leave out what isn't worth a question.
fn without_passing(mut view: BTreeMap<String, String>) -> BTreeMap<String, String> {
    // Results are out of date after merely going to another version.
    view.retain(|name, _| !PASSING.contains(&&**name) && !name.ends_with(" outdated"));
    view
}

impl App {
    /// Everything a project would keep that's worth a question before it's lost.
    pub(super) fn worth_keeping(&self) -> BTreeMap<String, String> {
        without_passing(self.view_to_save())
    }

    /// Things are safe the way they are in `view`.
    pub(super) fn count_as_saved(&mut self, view: BTreeMap<String, String>) {
        self.unsaved.saved = view;
        self.unsaved.looked = None;
        if let Some(d) = self.dataset.as_mut().filter(|d| d.rescued) {
            d.rescued = false;
            rescue::discard();
        }
    }

    /// Another network was opened. What changes from here on is worth a reminder.
    pub(super) fn start_noticing(&mut self) {
        self.unsaved.saved = self.worth_keeping();
        self.unsaved.looked = None;
    }

    /// Whether anything would be lost.
    fn has_changes(&self) -> bool {
        // A measurement turns things on and off by itself.
        let d = self.dataset.as_ref().filter(|_| self.bench.is_none());
        d.is_some_and(|d| d.rescued || self.worth_keeping() != self.unsaved.saved)
    }

    /// Keep the reminder and the window's title up to date.
    pub(super) fn notice_changes(&mut self, ctx: &egui::Context) {
        if let Some(looked) = self.unsaved.looked
            && looked.elapsed() < LOOK_EVERY
        {
            // The last change may come right before everything stands still.
            ctx.request_repaint_after(LOOK_EVERY - looked.elapsed());
            return;
        }
        self.unsaved.looked = Some(Instant::now());
        self.unsaved.found = self.has_changes();
        let Some(d) = &self.dataset else { return };
        let mark = if self.unsaved.found { "• " } else { "" };
        let title = format!("{mark}{} - data-analyzer", d.title);
        if self.unsaved.title != title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.unsaved.title = title;
        }
    }

    /// Show another network, after asking about unsaved changes.
    pub(super) fn load(&mut self, ctx: &egui::Context, source: Source) {
        if self.has_changes() {
            self.leaving = Some(Leaving::Open(source));
        } else {
            self.start_loading(ctx, source);
        }
    }

    /// Don't let the window close on unsaved changes.
    pub(super) fn guard_closing(&mut self, ctx: &egui::Context) {
        let is_closing = ctx.input(|i| i.viewport().close_requested());
        if is_closing && self.has_changes() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.leaving = Some(Leaving::Quit);
        }
    }

    /// Carry on with what was held up, now that the changes are dealt with.
    pub(super) fn leave(&mut self, ctx: &egui::Context) {
        if self.has_changes() {
            return;
        }
        match self.leaving.take() {
            Some(Leaving::Open(source)) => self.start_loading(ctx, source),
            Some(Leaving::Quit) => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            None => {}
        }
    }

    /// Ask what to do about unsaved changes.
    pub(super) fn ask_to_save(&mut self, ctx: &egui::Context) {
        if self.leaving.is_none() || self.saving.is_some() {
            return;
        }
        let (mut save, mut drop, mut cancel) = (false, false, false);
        let question = egui::Modal::new(egui::Id::unique("unsaved changes")).show(ctx, |ui| {
            ui.heading("Save your changes?");
            ui.label("They haven't been saved in a project yet, and would be lost.");
            if let Some(e) = &self.error {
                ui.colored_label(ui.visuals().error_fg_color, e);
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                save = ui.button("Save").clicked();
                drop = ui.button("Don't save").clicked();
                cancel = ui.button("Cancel").clicked();
            });
        });
        if save {
            // Carries on once it's saved.
            self.save(ctx, false);
        } else if drop {
            let now = self.worth_keeping();
            self.count_as_saved(now);
            self.leave(ctx);
        } else if cancel || question.should_close() {
            self.leaving = None;
        }
    }

    /// Offer what was put aside last time.
    pub(super) fn offer_rescued(&mut self, ctx: &egui::Context) {
        if !self.offering || self.loading.is_some() {
            return;
        }
        let (mut open, mut drop) = (false, false);
        egui::Modal::new(egui::Id::unique("rescued changes")).show(ctx, |ui| {
            ui.heading("Get back your changes?");
            ui.label("The app was closed last time before they were saved.");
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                open = ui.button("Open them").clicked();
                drop = ui.button("Throw away").clicked();
            });
        });
        if open || drop {
            self.offering = false;
        }
        if drop {
            rescue::discard();
        }
        if let Some(file) = rescue::file().filter(|_| open) {
            self.start_loading(ctx, Source::Rescued(file));
        }
    }

    /// Put unsaved changes aside. This is the last chance, with no way to ask.
    pub(super) fn rescue_changes(&self) {
        let Some(d) = self.dataset.as_ref().filter(|_| self.has_changes()) else {
            return;
        };
        let Some(file) = rescue::file() else {
            eprintln!("can't keep unsaved changes: no folder for them");
            return;
        };
        let mut view = self.view_to_save();
        let files = d.files.as_ref().and_then(|f| f.source.as_deref());
        rescue::describe(&mut view, &d.title, d.saved_at.as_deref(), files);
        let (network, history) = d.as_saved()();
        let repository = d.files.as_ref().map(|f| &*f.repository);
        let folder = file.parent().map_or(Ok(()), std::fs::create_dir_all);
        let result = folder.map_err(|e| e.to_string()).and_then(|()| {
            let places = &d.places;
            let history = history.as_deref();
            da_io::project::save(&file, &network, places, &view, history, repository)
        });
        if let Err(e) = result {
            eprintln!("can't keep unsaved changes in {}: {e}", file.display());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn looking_around_is_no_change() {
        let view = |entries: &[(&str, &str)]| -> BTreeMap<String, String> {
            let entries = entries.iter().map(|(a, b)| (a.to_string(), b.to_string()));
            without_passing(entries.collect())
        };
        let before = view(&[("camera", "1"), ("version", "2"), ("colour by", "area")]);
        let moved = [
            ("camera", "5"),
            ("version", "3"),
            ("selected", "a"),
            ("layers outdated", "true"),
            ("colour by", "area"),
        ];
        assert_eq!(before, view(&moved));
        assert_ne!(before, view(&[("colour by", "folder")]));
        assert_ne!(before, view(&[("colour by", "area"), ("pin 0", "a")]));
    }
}
