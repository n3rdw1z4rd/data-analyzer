//! The card about the selected node or folder, which floats over the 3D view with a line
//! to it.

use eframe::egui;
use glam::Vec2;

use super::App;
use super::pins::GOLD;
use super::rule::with_commas;
use crate::colour::swatch;
use crate::pins::Spot;

/// How wide the card is, small and with everything.
const SMALL: f32 = 230.0;
const LARGE: f32 = 320.0;
/// Details on the small card, and their longest length.
const MAX_DETAILS: usize = 4;
const MAX_DETAIL: usize = 40;

/// How the card is shown.
pub(super) struct Card {
    pub shown: bool,
    /// With everything there is to know.
    pub open: bool,
    /// Where its top right corner is, from that of the 3D view.
    at: egui::Vec2,
}

impl Default for Card {
    fn default() -> Self {
        Self {
            shown: true,
            open: false,
            at: egui::vec2(-12.0, 12.0),
        }
    }
}

impl App {
    /// The card, if something is selected. Returns where it is.
    pub(super) fn selection_card(&mut self, ui: &egui::Ui, rect: egui::Rect) -> Option<egui::Rect> {
        let what = self.chosen().filter(|_| self.card.shown)?;
        let d = self.dataset.as_ref()?;
        let name = what.title(&d.network, d.folders());
        let area = egui::Area::new(egui::Id::unique("selection"))
            .pivot(egui::Align2::RIGHT_TOP)
            .current_pos(rect.right_top() + self.card.at)
            .movable(true)
            .constrain_to(rect.shrink(4.0));
        let shown = area.show(ui.ctx(), |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                // Dragging moves the card rather than selecting its text.
                ui.style_mut().interaction.selectable_labels = false;
                ui.set_width(if self.card.open { LARGE } else { SMALL });
                ui.horizontal(|ui| {
                    if let Spot::Node(node) = what {
                        swatch(ui, self.colour_of(node));
                    }
                    let name = egui::RichText::new(name).strong();
                    ui.add(egui::Label::new(name).wrap());
                });
                if self.card.open {
                    let room = (rect.height() - 110.0).max(60.0);
                    egui::ScrollArea::vertical()
                        .max_height(room)
                        .auto_shrink([false, true])
                        .show(ui, |ui| match what {
                            Spot::Node(node) => self.selection_section(ui, node),
                            _ => self.folder_section(ui),
                        });
                } else {
                    match what {
                        Spot::Node(node) => self.brief(ui, node),
                        _ => self.folder_brief(ui),
                    }
                    let pins = self.dataset.as_ref().map(|d| &d.pins);
                    if pins.is_some_and(|p| p.on(what).is_some()) {
                        ui.colored_label(GOLD, "Pinned");
                    }
                }
                ui.add_space(2.0);
                if matches!(what, Spot::Folder(_)) {
                    self.folder_filters(ui);
                }
                self.card_buttons(ui, what);
            });
        });
        let card = shown.response.rect;
        if shown.response.dragged() {
            self.card.at = card.right_top() - rect.right_top();
        }
        Some(card)
    }

    /// The most important things about a node, in a few lines.
    fn brief(&self, ui: &mut egui::Ui, node: u32) {
        self.why_hidden(ui, node);
        let Some(d) = &self.dataset else { return };
        let mut details = d.network.columns.iter().filter_map(|column| {
            let value = column.values.show(node);
            (!value.is_empty()).then_some((&column.name, value))
        });
        for (name, value) in details.by_ref().take(MAX_DETAILS) {
            let short: String = value.chars().take(MAX_DETAIL).collect();
            let text = format!("{name}: {short}");
            let line = ui.add(egui::Label::new(egui::RichText::new(text).weak()).truncate());
            line.on_hover_text(value);
        }
        let more = details.count();
        let links = with_commas(d.network.degree(node) as u64);
        ui.label(match more {
            0 => format!("{links} links"),
            _ => format!("{links} links, {more} more details"),
        });
    }

    fn card_buttons(&mut self, ui: &mut egui::Ui, what: Spot) {
        let mut close = false;
        ui.horizontal(|ui| {
            let word = if self.card.open { "Less" } else { "More" };
            let hint = "Everything there is to know, and all links";
            if ui.button(word).on_hover_text(hint).clicked() {
                self.card.open = !self.card.open;
            }
            let pins = self.dataset.as_ref().map(|d| &d.pins);
            let is_pinned = pins.is_some_and(|p| p.on(what).is_some());
            if !is_pinned && ui.button("Pin").clicked() {
                self.pin(what);
                // That's where its note is.
                self.card.open = true;
            }
            close = ui
                .button("×")
                .on_hover_text("Clear the selection (Esc)")
                .clicked();
        });
        if close {
            self.clear_selection();
        }
    }

    /// The line from the card to its node or folder, unless that can't be seen or is
    /// under the card.
    pub(super) fn card_line(&self, rect: egui::Rect, card: egui::Rect) -> Option<egui::Shape> {
        let stroke = egui::Stroke::new(1.5, egui::Color32::from_white_alpha(150));
        if let Some(c) = &self.container {
            let (at, radius) = self.ring(c.folder, rect)?;
            let line = line_ends(at, radius + 1.0, card)?;
            return Some(egui::Shape::line_segment(line, stroke));
        }
        let node = self.selected.filter(|_| self.moving.is_none())?;
        let d = self.dataset.as_ref()?;
        let is_now = self.timeline.as_ref().is_none_or(|t| t.shows(node));
        if !d.is_shown(node) || !is_now {
            return None;
        }
        let size = Vec2::new(rect.width(), rect.height());
        let (at, scale) = self.camera.to_screen(d.place(node), size)?;
        let at = rect.min + egui::vec2(at.x, at.y);
        // The selected node is drawn larger, and never tiny.
        let radius = (d.radii[node as usize] * self.settings.node_scale * scale * 1.25).max(7.0);
        let [from, to] = line_ends(at, radius + 2.0, card)?;
        Some(egui::Shape::line_segment([from, to], stroke))
    }
}

/// Where a line from a circle to the nearest side of a card begins and ends. None if
/// they touch.
fn line_ends(at: egui::Pos2, radius: f32, card: egui::Rect) -> Option<[egui::Pos2; 2]> {
    let to = card.clamp(at);
    let way = to - at;
    let far = way.length();
    (far > radius).then(|| [at + way * (radius / far), to])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_go_from_the_nodes_edge_to_the_nearest_side() {
        let card = egui::Rect::from_min_max(egui::pos2(100.0, 0.0), egui::pos2(200.0, 50.0));
        let line = line_ends(egui::pos2(0.0, 20.0), 10.0, card);
        assert_eq!(
            line,
            Some([egui::pos2(10.0, 20.0), egui::pos2(100.0, 20.0)])
        );
        // Near a corner it goes to that.
        let [_, to] = line_ends(egui::pos2(300.0, 90.0), 10.0, card).unwrap();
        assert_eq!(to, egui::pos2(200.0, 50.0));
        // Under the card, or touching it.
        assert_eq!(line_ends(egui::pos2(150.0, 20.0), 10.0, card), None);
        assert_eq!(line_ends(egui::pos2(95.0, 20.0), 10.0, card), None);
    }
}
