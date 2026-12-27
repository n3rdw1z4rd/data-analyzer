//! Going from version to version of a network.

use eframe::egui;

use super::{App, styles};
use crate::dataset::Source;

impl App {
    /// The button to load earlier versions, if the file is in a Git repository.
    pub(super) fn history_button(&mut self, ui: &mut egui::Ui) {
        let Some(d) = &self.dataset else { return };
        if d.in_git.is_none() || d.versions.is_some() {
            return;
        }
        let button = egui::Button::new("Load its history");
        let hint = "Reads every version of this file from its Git repository";
        let button = ui.add_enabled(!self.busy(), button).on_hover_text(hint);
        if button.clicked() {
            self.load_history(&ui.ctx().clone());
        }
    }

    /// Load earlier versions of the file that's open.
    pub(super) fn load_history(&mut self, ctx: &egui::Context) {
        let Some(d) = &self.dataset else { return };
        let choice = d.table_choice();
        if let Some(path) = d.in_git.clone() {
            self.load(ctx, Source::Git(path, choice));
        }
    }

    /// Look at another version. Nodes stay where they are.
    pub(super) fn go_to_version(&mut self, version: usize) {
        let Some(d) = &mut self.dataset else { return };
        if d.versions.as_ref().is_none_or(|v| v.now == version) {
            return;
        }
        // It would be about the version that was shown until now.
        self.finding.stop();
        d.go_to_version(version);
        match self.colouring.by_change {
            true => self.colouring = d.colouring_by_change(),
            false => self.colouring.follow(&d.network),
        }
        self.version_changed();
    }

    /// Show the version that was just gone to, or compared.
    pub(super) fn version_changed(&mut self) {
        let (Some(d), Some(table)) = (&mut self.dataset, &mut self.table) else {
            return;
        };
        table.absent.clone_from(&d.absent);
        table.links_changed(&d.network, !d.has_direction());
        let styles = styles(d, &self.colouring, table, None, &self.several.nodes);
        let shown =
            self.renderer
                .set_network(&self.gpu.device, &d.positions, &styles, &d.links_to_draw());
        if let Err(e) = shown {
            self.error = Some(e);
        }
        self.detail.forget_limit();
        self.moving = None;
        self.hovered = None;
        self.sight.forget();
        self.picked_at = None;
        self.stale = true;
        self.scan();
    }

    /// Play on, and go one back or ahead with the arrow keys. Returns whether it's
    /// playing.
    pub(super) fn step_versions(&mut self, ctx: &egui::Context, dt: f32) -> bool {
        let Some(v) = self.dataset.as_mut().and_then(|d| d.versions.as_mut()) else {
            return false;
        };
        let mut to = v.step(dt);
        // Not while typing.
        if !ctx.egui_wants_keyboard_input() {
            let pressed = |key| ctx.input(|i| i.key_pressed(key));
            if pressed(egui::Key::ArrowLeft) {
                to = Some(v.now.saturating_sub(1));
                v.playing = false;
            }
            if pressed(egui::Key::ArrowRight) {
                to = Some((v.now + 1).min(v.count() - 1));
                v.playing = false;
            }
        }
        let playing = v.playing;
        if let Some(to) = to {
            self.go_to_version(to);
        }
        playing
    }

    /// Play or pause.
    pub(super) fn play_versions(&mut self) {
        let versions = self.dataset.as_mut().and_then(|d| d.versions.as_mut());
        if versions.is_some_and(|v| v.toggle()) {
            self.go_to_version(0);
        }
    }

    /// Go to the version that someone chose, and stop playing.
    pub(super) fn choose_version(&mut self, version: usize) {
        if let Some(v) = self.dataset.as_mut().and_then(|d| d.versions.as_mut()) {
            v.playing = false;
        }
        self.go_to_version(version);
    }
}
