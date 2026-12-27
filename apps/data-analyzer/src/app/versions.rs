//! Going from version to version of a network.

use eframe::egui;

use super::bottom::Tab;
use super::{App, styles};
use crate::dataset::Source;

/// Height of the overview, in points.
const TRACK_HEIGHT: f32 = 34.0;
/// Left free below them, so that they never need a scroll bar.
const ROOM_BELOW: f32 = 8.0;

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
        let rows = d.table.as_ref().map(|(_, rows)| *rows);
        if let Some(path) = d.in_git.clone() {
            self.load(ctx, Source::Git(path, rows));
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

    /// The button to play or pause.
    pub(super) fn version_play(&mut self, ui: &mut egui::Ui) {
        let Some(v) = self.dataset.as_mut().and_then(|d| d.versions.as_mut()) else {
            return;
        };
        // As wide either way, so the rest doesn't shift.
        let word = if v.playing { "Pause" } else { "Play " };
        if ui.button(word).clicked() && v.toggle() {
            self.go_to_version(0);
        }
    }

    /// Everything to go through versions with, and to choose which to compare.
    pub(super) fn version_controls(&mut self, ui: &mut egui::Ui) {
        let mut to = None;
        ui.horizontal(|ui| {
            self.version_play(ui);
            let Some(v) = self.dataset.as_mut().and_then(|d| d.versions.as_mut()) else {
                return;
            };
            let (is_first, is_last) = (v.now == 0, v.now + 1 == v.count());
            let hint = "Or press the left and right arrow keys";
            let back = ui.add_enabled(!is_first, egui::Button::new("Back"));
            if back.on_hover_text(hint).clicked() {
                to = Some(v.now - 1);
                v.playing = false;
            }
            let next = ui.add_enabled(!is_last, egui::Button::new("Next"));
            if next.on_hover_text(hint).clicked() {
                to = Some(v.now + 1);
                v.playing = false;
            }
            ui.add(egui::Slider::new(&mut v.duration, 3.0..=120.0).text("seconds to play"));
            ui.label(egui::RichText::new(v.describe()).strong());
        });
        if let Some(to) = to {
            self.go_to_version(to);
        }
        let Some(v) = self.dataset.as_ref().and_then(|d| d.versions.as_ref()) else {
            return;
        };
        // Commits can say a lot, so on a line of its own.
        let about = format!("{}: {}", v.describe_change(), v.version().name);
        ui.add(egui::Label::new(about).truncate());
        let Some(v) = self.dataset.as_ref().and_then(|d| d.versions.as_ref()) else {
            return;
        };
        let mut base = v.compared.as_ref().map(|c| c.base);
        ui.horizontal(|ui| {
            let mut compares = base.is_some();
            let hint = "Shows what's different. Shift-click below to choose which.";
            let tick = ui.checkbox(&mut compares, "Compare with");
            if tick.on_hover_text(hint).changed() {
                // From the start, or from here on if this is the start.
                base = compares.then(|| if v.now == 0 { v.count() - 1 } else { 0 });
            }
            if let Some(base) = &mut base {
                let mut number = *base + 1;
                ui.add(egui::DragValue::new(&mut number).range(1..=v.count()));
                *base = number - 1;
                if v.now > 0 && ui.button("The one before").clicked() {
                    *base = v.now - 1;
                }
                ui.add(egui::Label::new(egui::RichText::new(v.name_of(*base)).weak()).truncate());
            }
        });
        self.compare_with(base);
        // The bars take the room that's left.
        let height = (ui.available_height() - ROOM_BELOW).max(TRACK_HEIGHT);
        self.version_track(ui, height);
    }

    /// How much every version changed, to click or drag on to go to one.
    pub(super) fn version_track(&mut self, ui: &mut egui::Ui, height: f32) {
        let Some(v) = self.dataset.as_mut().and_then(|d| d.versions.as_mut()) else {
            return;
        };
        let (mut to, mut chosen) = (None, None);
        let base = v.compared.as_ref().map(|c| c.base);
        let size = egui::vec2(ui.available_width(), height);
        let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click_and_drag());
        if let Some(p) = response.interact_pointer_pos() {
            let at = v.at_share((p.x - rect.left()) / rect.width());
            if ui.input(|i| i.modifiers.shift) {
                chosen = Some(at);
            } else {
                to = Some(at);
                v.playing = false;
            }
        }
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 2.0, ui.visuals().extreme_bg_color);
        let width = rect.width() / v.bars.len() as f32;
        let now = v.bar_of(to.unwrap_or(v.now));
        for (i, &height) in v.bars.iter().enumerate() {
            let left = rect.left() + i as f32 * width;
            let column = egui::Rect::from_min_max(
                egui::pos2(left, rect.top()),
                egui::pos2(left + (width - 1.0).max(1.0), rect.bottom()),
            );
            let mut colour = ui.visuals().widgets.inactive.bg_fill;
            let is_base = base.is_some_and(|b| v.bar_of(b) == i);
            if is_base {
                painter.rect_filled(column, 0.0, ui.visuals().selection.bg_fill);
            }
            if i == now {
                painter.rect_filled(column, 0.0, egui::Color32::from_gray(70));
                colour = egui::Color32::WHITE;
            }
            let mut bar = column;
            *bar.top_mut() = rect.bottom() - height * (rect.height() - 4.0);
            painter.rect_filled(bar, 0.0, colour);
        }
        if chosen.is_some() {
            if base.is_none() {
                // That's where the differences are listed.
                self.show_tab(Tab::Timeline);
            }
            self.compare_with(chosen);
        }
        if let Some(to) = to {
            self.go_to_version(to);
        }
    }
}
