//! Pinning nodes, links and folders, and writing notes.

use eframe::egui;

use super::{App, panel};
use crate::pins::Spot;

/// The color of pins, in the 3D view and beside notes.
pub(super) const GOLD: egui::Color32 = egui::Color32::from_rgb(0xff, 0xd7, 0x4a);

impl App {
    /// The tab with every pin and its note. A click goes to one.
    pub(super) fn pins_tab(&mut self, ui: &mut egui::Ui) {
        let chosen = self.chosen();
        let Some(d) = &mut self.dataset else { return };
        self.work.bar(ui, |ui| {
            let hint = "Copies all pins and notes as text, to paste in a document";
            let copy = egui::Button::new("Copy all");
            let has_any = !d.pins.list().is_empty();
            if ui.add_enabled(has_any, copy).on_hover_text(hint).clicked() {
                ui.ctx()
                    .copy_text(d.pins.as_text(&d.network, d.folders(), &d.title));
            }
            if let Some(pin) = d.pins.removed() {
                let title = pin.spot.title(&d.network, d.folders());
                let undo = ui.button("Undo").clicked();
                ui.weak(format!("Unpinned {title}"));
                if undo {
                    d.pins.undo();
                }
            }
        });
        ui.add_space(4.0);
        if d.pins.list().is_empty() {
            ui.weak("Select a node and press Pin to keep it here, with a note.");
            return;
        }
        let (mut go_to, mut unpinned) = (None, None);
        let height = ui.available_height();
        panel::list(ui, "pins", height, |ui| {
            egui::Grid::new("pins").num_columns(3).show(ui, |ui| {
                for pin in d.pins.list() {
                    let is_selected = chosen == Some(pin.spot);
                    let title = pin.spot.title(&d.network, d.folders());
                    let line = ui.selectable_label(is_selected, title);
                    if line.on_hover_text(&pin.note).clicked() {
                        go_to = Some(pin.spot);
                    }
                    if ui.small_button("Unpin").clicked() {
                        unpinned = Some(pin.spot);
                    }
                    ui.horizontal(|ui| {
                        if !pin.spot.is_there(&d.network) {
                            ui.weak("Not linked now");
                        }
                        let mut lines = pin.note.lines();
                        if let Some(first) = lines.find(|l| !l.trim().is_empty()) {
                            ui.weak(first.trim()).on_hover_text(&pin.note);
                        }
                    });
                    ui.end_row();
                }
            });
        });
        if let Some(spot) = unpinned {
            d.pins.remove(spot);
        }
        if let Some(spot) = go_to {
            self.go_to_spot(spot);
        }
    }

    /// Pin a node or folder, unless it is already.
    pub(super) fn pin(&mut self, what: Spot) {
        let Some(d) = &mut self.dataset else { return };
        // Why it stands out is a good start for a note.
        let odd = d.oddities.as_ref().filter(|o| !o.outdated);
        let why = odd.and_then(|o| match what {
            Spot::Node(node) => o.about(&d.network, node),
            _ => None,
        });
        d.pins.add(what, why.unwrap_or_default());
    }

    /// Notes for what's selected, and for the links of a node, with a way to unpin
    /// them.
    pub(super) fn pins_on(&mut self, ui: &mut egui::Ui, what: Spot) {
        let Some(d) = &mut self.dataset else { return };
        let spots: Vec<Spot> = d.pins.list().iter().map(|p| p.spot).collect();
        for spot in spots.into_iter().filter(|&s| match what {
            Spot::Node(node) => s.touches(node),
            _ => s == what,
        }) {
            let title = match spot {
                Spot::Node(_) | Spot::Folder(_) => "Pinned".to_string(),
                Spot::Link([a, b]) => {
                    let other = if what == Spot::Node(a) { b } else { a };
                    format!("Pinned link to {}", d.network.names[other as usize])
                }
            };
            let mut unpin = false;
            ui.horizontal(|ui| {
                ui.colored_label(GOLD, title);
                unpin = ui.small_button("Unpin").clicked();
            });
            let mut note = d.pins.on(spot).map_or(String::new(), |p| p.note.clone());
            let editor = egui::TextEdit::multiline(&mut note)
                // Its own, so that the cursor doesn't move on to another's note.
                .id_salt(match spot {
                    Spot::Node(n) => ("note", n, n),
                    Spot::Link([a, b]) => ("note", a, b),
                    Spot::Folder(f) => ("folder note", f as u32, 0),
                })
                .hint_text("Why does this matter?")
                .desired_rows(3)
                .desired_width(270.0);
            if ui.add(editor).changed() {
                d.pins.write(spot, note);
            }
            if unpin {
                d.pins.remove(spot);
            }
        }
    }

    /// Mark pins in the 3D view: rings around nodes, and lines for links.
    pub(super) fn draw_pins(&self, painter: &egui::Painter, rect: egui::Rect) {
        let Some(d) = &self.dataset else { return };
        let size = glam::Vec2::new(rect.width(), rect.height());
        let is_shown = |n: u32| d.is_shown(n) && self.timeline.as_ref().is_none_or(|t| t.shows(n));
        // Where a node is on screen, and its radius there.
        let place = |n: u32| {
            let (at, scale) = self.camera.to_screen(d.place(n), size)?;
            let radius = d.radii[n as usize] * self.settings.node_scale * scale;
            is_shown(n).then_some((rect.min + egui::vec2(at.x, at.y), radius))
        };
        let stroke = egui::Stroke::new(2.0, GOLD);
        for pin in d.pins.list() {
            match pin.spot {
                Spot::Node(n) => {
                    if let Some((at, radius)) = place(n) {
                        painter.circle_stroke(at, radius.max(4.0) + 3.0, stroke);
                    }
                }
                Spot::Link([a, b]) if pin.spot.is_there(&d.network) => {
                    if let (Some((a, _)), Some((b, _))) = (place(a), place(b)) {
                        painter.line_segment([a, b], stroke);
                    }
                }
                Spot::Link(_) => {}
                Spot::Folder(folder) => {
                    if let Some((center, radius)) = self.ring(folder, rect) {
                        painter.circle_stroke(center, radius + 2.0, stroke);
                    }
                }
            }
        }
    }
}
