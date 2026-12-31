//! The inspector about the selected nodes or folder, which floats over the 3D view with a line
//! to each.

use da_core::Column;
use eframe::egui;
use glam::Vec2;

use super::pins::GOLD;
use super::several::MAX_PINS;
use super::words::with_commas;
use super::{App, panel};
use crate::color::swatch;
use crate::dataset::Arrangement;
use crate::pins::Spot;

/// How wide the inspector is, small and with everything.
const SMALL: f32 = 320.0;
const LARGE: f32 = 320.0;
/// Details on the small inspector, and their longest length.
const MAX_DETAILS: usize = 4;
const MAX_DETAIL: usize = 40;
/// With more nodes than this, lines to all of them would only be in the way.
const MAX_LINES: usize = 12;

/// With less than this part of the view beside the inspector, everything stays in the middle
/// of the whole view.
const LEAST_FREE: f32 = 0.4;

/// How the inspector is shown.
pub(super) struct Inspector {
    pub shown: bool,
    /// With everything there is to know.
    pub open: bool,
    /// Where its top right corner is, from that of the 3D view.
    at: egui::Vec2,
}

impl Default for Inspector {
    fn default() -> Self {
        Self {
            shown: true,
            open: false,
            at: egui::vec2(-12.0, 12.0),
        }
    }
}

/// The part of the 3D view beside the inspector.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Free {
    /// Its middle, where −1 is the left edge of the view and 1 the right.
    pub aside: f32,
    /// How much of the view's width it has.
    pub share: f32,
}

impl Default for Free {
    fn default() -> Self {
        Self {
            aside: 0.0,
            share: 1.0,
        }
    }
}

impl Free {
    /// The larger side beside the inspector, or the whole view if neither has much room.
    pub fn beside(inspector: egui::Rect, view: egui::Rect) -> Self {
        let width = view.width().max(1.0);
        let left = (inspector.left() - view.left()) / width;
        let right = (view.right() - inspector.right()) / width;
        let share = left.max(right);
        if share < LEAST_FREE {
            return Self::default();
        }
        let aside = if left >= right {
            share - 1.0
        } else {
            1.0 - share
        };
        Self { aside, share }
    }
}

impl App {
    /// Open the inspector, even if it was closed: whoever clicks something wants to know about it.
    pub(super) fn show_inspector(&mut self) {
        self.inspector.shown = true;
    }

    /// The inspector, if something is selected. Returns where it is.
    pub(super) fn draw_inspector(&mut self, ui: &egui::Ui, rect: egui::Rect) -> Option<egui::Rect> {
        if !self.inspector.shown || !self.has_selection() {
            return None;
        }
        // None stands for several nodes.
        let what = self.chosen();
        let d = self.dataset.as_ref()?;
        let name = match what {
            Some(what) => what.title(&d.network, d.folders()),
            None => format!("{} nodes", with_commas(self.several.nodes.len() as u64)),
        };
        let area = egui::Area::new(egui::Id::unique("selection"))
            .pivot(egui::Align2::RIGHT_TOP)
            .current_pos(rect.right_top() + self.inspector.at)
            .movable(true)
            .constrain_to(rect.shrink(4.0));
        let shown = area.show(ui.ctx(), |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                // Dragging moves the inspector rather than selecting its text.
                ui.style_mut().interaction.selectable_labels = false;
                ui.set_width(if self.inspector.open { LARGE } else { SMALL });
                let area = ui.available_rect_before_wrap();
                ui.horizontal(|ui| {
                    ui.set_max_width(area.width() - panel::CORNER);
                    if let Some(Spot::Node(node)) = what {
                        swatch(ui, self.color_of(node));
                    }
                    let name = egui::RichText::new(name).strong();
                    ui.add(egui::Label::new(name).wrap());
                });
                let hint = "Close it. Selecting something brings it back.";
                if panel::corner_button(ui, area, hint) {
                    self.inspector.shown = false;
                }
                if self.inspector.open {
                    let room = (rect.height() - 110.0).max(60.0);
                    egui::ScrollArea::vertical()
                        .max_height(room)
                        .auto_shrink([false, true])
                        .show(ui, |ui| match what {
                            Some(Spot::Node(node)) => self.selection_section(ui, node),
                            Some(_) => self.folder_section(ui),
                            None => self.several_section(ui),
                        });
                } else {
                    match what {
                        Some(Spot::Node(node)) => self.brief(ui, node),
                        Some(_) => self.folder_brief(ui),
                        None => self.several_brief(ui),
                    }
                    let pins = self.dataset.as_ref().map(|d| &d.pins);
                    if pins.is_some_and(|p| what.is_some_and(|w| p.on(w).is_some())) {
                        ui.colored_label(GOLD, "Pinned");
                    }
                }
                ui.add_space(2.0);
                match what {
                    Some(Spot::Folder(_)) => self.folder_filters(ui),
                    None => self.several_filters(ui),
                    _ => {}
                }
                self.inspector_buttons(ui, what);
            });
        });
        let inspector = shown.response.rect;
        if shown.response.dragged() {
            self.inspector.at = inspector.right_top() - rect.right_top();
        }
        Some(inspector)
    }

    /// The most important things about a node, in a few lines.
    fn brief(&self, ui: &mut egui::Ui, node: u32) {
        self.why_hidden(ui, node);
        let Some(d) = &self.dataset else { return };
        // What somebody asked a Table tool for matters most.
        let is_made = |column: &&Column| d.source_of(&column.name).is_some();
        let made = d.about().filter(is_made);
        let columns = made.chain(d.about().filter(|c| !is_made(c)));
        let mut details = columns.filter_map(|column| {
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

    fn inspector_buttons(&mut self, ui: &mut egui::Ui, what: Option<Spot>) {
        let (mut clear, mut linked) = (false, false);
        ui.horizontal(|ui| {
            let word = if self.inspector.open { "Less" } else { "More" };
            let hint = "Everything there is to know, and all links";
            if ui.button(word).on_hover_text(hint).clicked() {
                self.inspector.open = !self.inspector.open;
            }
            let pins = self.dataset.as_ref().map(|d| &d.pins);
            let is_pinned = |spot| pins.is_some_and(|p| p.on(spot).is_some());
            let nodes = &self.several.nodes;
            let (all_pinned, word) = match what {
                Some(what) => (is_pinned(what), "Pin"),
                None => (nodes.iter().all(|&n| is_pinned(Spot::Node(n))), "Pin all"),
            };
            let can_pin = nodes.len() <= MAX_PINS;
            if !all_pinned && can_pin && ui.button(word).clicked() {
                self.pin_selection();
                // That's where the note of a single one is.
                self.inspector.open |= what.is_some();
            }
            if let Some(Spot::Node(node)) = what
                && self.can_open(node)
            {
                let hint = "Opens the file in the app your system has for it";
                if ui.button("Open").on_hover_text(hint).clicked() {
                    self.open_file(node);
                }
            }
            if !matches!(what, Some(Spot::Folder(_))) {
                let hint = "Adds every node that a line leads to: by a link, or as a match";
                let button = ui.button("Select Linked").on_hover_text(hint);
                linked = button.clicked();
            }
            let hint = "Select nothing (Esc)";
            clear = ui.button("Clear").on_hover_text(hint).clicked();
        });
        if linked {
            self.select_linked();
        }
        if clear {
            self.clear_selection();
        }
    }

    /// Whether a node is a file to open: when files are arranged by folder, and it's known
    /// where they are.
    fn can_open(&self, node: u32) -> bool {
        let Some(d) = &self.dataset else { return false };
        d.arrangement == Arrangement::Folders
            && d.files.as_ref().is_some_and(|f| f.source.is_some())
            && !d.absent[node as usize]
    }

    /// Open a file in the app that the system has for it.
    fn open_file(&mut self, node: u32) {
        let Some(d) = &self.dataset else { return };
        let Some(files) = &d.files else { return };
        let name = &d.network.names[node as usize];
        let opened = files.on_disk(name).and_then(|file| {
            // Rust: "detached" doesn't wait until that app is closed.
            open::that_detached(file).map_err(|e| format!("Can't open {name}: {e}"))
        });
        self.error = opened.err();
    }

    /// Lines from the inspector to its nodes or folder, except to what can't be seen or is
    /// under the inspector.
    pub(super) fn inspector_lines(
        &self,
        rect: egui::Rect,
        inspector: egui::Rect,
    ) -> Option<egui::Shape> {
        let stroke = egui::Stroke::new(1.5, egui::Color32::from_white_alpha(150));
        if let Some(c) = &self.container {
            let (at, radius) = self.ring(c.folder, rect)?;
            let line = line_ends(at, radius + 1.0, inspector)?;
            return Some(egui::Shape::line_segment(line, stroke));
        }
        if self.moving.is_some() || self.several.nodes.len() > MAX_LINES {
            return None;
        }
        let lines = self.chosen_nodes().iter();
        let lines = lines.filter_map(|&n| self.line_to(n, rect, inspector));
        let lines = lines.map(|ends| egui::Shape::line_segment(ends, stroke));
        Some(egui::Shape::Vec(lines.collect()))
    }

    /// The ends of the line from the inspector to one node.
    fn line_to(
        &self,
        node: u32,
        rect: egui::Rect,
        inspector: egui::Rect,
    ) -> Option<[egui::Pos2; 2]> {
        let d = self.dataset.as_ref()?;
        let is_now = self.timeline.as_ref().is_none_or(|t| t.shows(node));
        if !d.is_shown(node) || !is_now {
            return None;
        }
        let size = Vec2::new(rect.width(), rect.height());
        let (at, scale) = self.camera.to_screen(d.place(node), size)?;
        let at = rect.min + egui::vec2(at.x, at.y);
        // Selected nodes are drawn larger, and never tiny.
        let least = if self.selected.is_some() { 7.0 } else { 4.5 };
        let radius = d.radii[node as usize] * self.settings.node_scale * scale * 1.25;
        line_ends(at, radius.max(least) + 2.0, inspector)
    }
}

/// Where a line from a circle to the nearest side of a inspector begins and ends. None if
/// they touch.
fn line_ends(at: egui::Pos2, radius: f32, inspector: egui::Rect) -> Option<[egui::Pos2; 2]> {
    let to = inspector.clamp(at);
    let way = to - at;
    let far = way.length();
    (far > radius).then(|| [at + way * (radius / far), to])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_larger_side_of_the_inspector_is_free() {
        let view = egui::Rect::from_min_size(egui::pos2(100.0, 0.0), egui::vec2(1000.0, 500.0));
        let inspector = |from: f32, to: f32| {
            let inspector = egui::Rect::from_x_y_ranges(from..=to, 10.0..=90.0);
            let free = Free::beside(inspector, view);
            (free.aside, free.share)
        };
        assert_eq!(inspector(850.0, 1100.0), (-0.25, 0.75));
        assert_eq!(inspector(100.0, 350.0), (0.25, 0.75));
        assert_eq!(inspector(400.0, 800.0), (0.0, 1.0), "in the middle");
    }

    #[test]
    fn lines_go_from_the_nodes_edge_to_the_nearest_side() {
        let inspector = egui::Rect::from_min_max(egui::pos2(100.0, 0.0), egui::pos2(200.0, 50.0));
        let line = line_ends(egui::pos2(0.0, 20.0), 10.0, inspector);
        assert_eq!(
            line,
            Some([egui::pos2(10.0, 20.0), egui::pos2(100.0, 20.0)])
        );
        // Near a corner it goes to that.
        let [_, to] = line_ends(egui::pos2(300.0, 90.0), 10.0, inspector).unwrap();
        assert_eq!(to, egui::pos2(200.0, 50.0));
        // Under the inspector, or touching it.
        assert_eq!(line_ends(egui::pos2(150.0, 20.0), 10.0, inspector), None);
        assert_eq!(line_ends(egui::pos2(95.0, 20.0), 10.0, inspector), None);
    }
}
