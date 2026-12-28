//! Several nodes selected together: picking them in the 3D view, and what their card
//! says.

use da_analysis::layers::Toward;
use da_core::Network;
use eframe::egui;
use glam::{Vec2, Vec3};

use super::tools::Pick;
use super::words::with_commas;
use super::{App, panel};
use crate::dataset::Arrangement;
use crate::pins::Spot;

/// Shared details on the small card, and their longest length.
const MAX_DETAILS: usize = 4;
const MAX_DETAIL: usize = 40;
/// Nodes listed on the card.
const MAX_LISTED: usize = 300;
/// Pinning more than this at once is probably a mistake.
pub(super) const MAX_PINS: usize = 50;

/// Where the button for selecting is, from the left edge, and its size.
const BESIDE_CUBE: f32 = 118.0;
const SELECT: egui::Vec2 = egui::vec2(76.0, 22.0);

/// A rectangle being dragged around nodes.
#[derive(Clone, Copy)]
pub(super) struct Area {
    from: egui::Pos2,
    /// Whether nodes that were selected before stay so.
    is_adding: bool,
}

/// Two or more nodes that are selected together, or none.
#[derive(Debug, Default, PartialEq)]
pub(super) struct Several {
    /// In the order of the file.
    pub nodes: Vec<u32>,
    /// Links with both ends among them.
    within: usize,
    /// Links with one end among them.
    crossing: usize,
    /// The columns where all of them have the same value, and that value.
    shared: Vec<(String, String)>,
}

impl Several {
    fn new(nodes: Vec<u32>, network: &Network) -> Self {
        let mut inside = vec![false; network.names.len()];
        nodes.iter().for_each(|&n| inside[n as usize] = true);
        let (mut within, mut crossing) = (0, 0);
        for ends in network.graph.links() {
            match ends.map(|n| inside[n as usize]) {
                [true, true] => within += 1,
                [false, false] => {}
                _ => crossing += 1,
            }
        }
        let shared = network.columns.iter().filter_map(|column| {
            let value = column.values.show(*nodes.first()?);
            let is_same = |&n: &u32| column.values.show(n) == value;
            // Rust: `all` stops at the first that differs, so this is quick.
            (!value.is_empty() && nodes.iter().all(is_same)).then(|| (column.name.clone(), value))
        });
        Self {
            shared: shared.collect(),
            nodes,
            within,
            crossing,
        }
    }

    pub fn has(&self, node: u32) -> bool {
        self.nodes.binary_search(&node).is_ok()
    }
}

/// Add nodes to those selected. If they all are already, take them out instead.
fn combine(selected: &[u32], more: &[u32]) -> Vec<u32> {
    let mut nodes = selected.to_vec();
    nodes.sort_unstable();
    if more.iter().all(|n| nodes.binary_search(n).is_ok()) {
        nodes.retain(|n| !more.contains(n));
    } else {
        nodes.extend(more);
        nodes.sort_unstable();
        nodes.dedup();
    }
    nodes
}

impl App {
    /// The selected nodes: one, several or none. A folder isn't one.
    pub(super) fn chosen_nodes(&self) -> &[u32] {
        match self.selected.as_slice() {
            [] => &self.several.nodes,
            one => one,
        }
    }

    pub(super) fn is_chosen(&self, node: u32) -> bool {
        self.selected == Some(node) || self.several.has(node)
    }

    /// Whether anything is selected: nodes or a folder.
    pub(super) fn has_selection(&self) -> bool {
        self.chosen().is_some() || !self.several.nodes.is_empty()
    }

    /// Select exactly these nodes.
    pub(super) fn choose_nodes(&mut self, mut nodes: Vec<u32>) {
        nodes.sort_unstable();
        nodes.dedup();
        match nodes[..] {
            [] => self.choose(None),
            [node] => self.choose(Some(Spot::Node(node))),
            _ if self.several.nodes == nodes => {}
            _ => {
                let Some(d) = &self.dataset else { return };
                self.several = Several::new(nodes, &d.network);
                self.commits_with = None;
                self.selected = None;
                self.container = None;
                self.scan();
                // Their rings are part of how nodes look.
                self.recolor();
            }
        }
    }

    /// Add nodes to the selection, or take them out if they all are in it. A selected
    /// folder counts as the files in it.
    pub(super) fn choose_more(&mut self, more: &[u32]) {
        let selected = match &self.container {
            Some(folder) => &folder.files,
            None => self.chosen_nodes(),
        };
        self.choose_nodes(combine(selected, more));
        self.look_later = true;
    }

    /// The same for a node, or all files in a folder.
    pub(super) fn choose_more_at(&mut self, what: Spot) {
        let nodes = match (what, self.dataset.as_ref()) {
            (Spot::Node(node), _) => vec![node],
            (Spot::Folder(folder), Some(d)) => d.files.as_ref().map_or(Vec::new(), |files| {
                files.container(folder, &d.absent, &[]).files
            }),
            _ => return,
        };
        if !nodes.is_empty() {
            self.choose_more(&nodes);
        }
    }

    /// Look at the selection once the keys for adding to it are let go. Moving before
    /// that would pull the picture away from under the pointer.
    pub(super) fn look_when_ready(&mut self, ctx: &egui::Context) {
        let is_adding = ctx.input(|i| i.modifiers.command || i.modifiers.ctrl || i.modifiers.shift);
        if self.look_later && !is_adding && self.area.is_none() {
            self.look_later = false;
            self.look_at_selection();
        }
    }

    /// Drag a rectangle around nodes to select them: always while **Select** is on, or
    /// with Command or Control held to add them. Returns whether that's going on, and
    /// the view should keep still.
    pub(super) fn drag_area(&mut self, r: &egui::Response, rect: egui::Rect) -> bool {
        let (keys, pressed, now) = r.ctx.input(|i| {
            let p = &i.pointer;
            (i.modifiers, p.press_origin(), p.latest_pos())
        });
        // On a Mac, `command` is only the Command key, and a click with Control held can
        // arrive as one with the right button.
        let is_adding = keys.command || keys.ctrl;
        let is_started = r.drag_started_by(egui::PointerButton::Primary)
            || (keys.ctrl && r.drag_started_by(egui::PointerButton::Secondary));
        if is_started && (is_adding || self.selecting) {
            let is_adding = is_adding || keys.shift;
            self.area = pressed.map(|from| Area { from, is_adding });
        }
        let (Some(area), Some(to)) = (self.area, now) else {
            return self.area.is_some();
        };
        if !r.dragged() {
            self.area = None;
            let found = self.nodes_in(egui::Rect::from_two_pos(area.from, to), rect);
            if !area.is_adding {
                self.choose_nodes(found);
                self.look_later = true;
            } else if found.iter().any(|&n| !self.is_chosen(n)) {
                // Unlike with a click, those that are in already stay.
                self.choose_more(&found);
            }
        }
        true
    }

    /// The button beside the cube that makes dragging select nodes.
    pub(super) fn select_button(&mut self, ui: &mut egui::Ui, view: egui::Rect) {
        let corner = view.left_bottom() + egui::vec2(BESIDE_CUBE, -SELECT.y - 10.0);
        if !view.contains_rect(egui::Rect::from_min_size(corner, SELECT)) {
            return;
        }
        let button = egui::Button::selectable(self.selecting, "Select").frame_when_inactive(true);
        let button = ui.place(egui::Rect::from_min_size(corner, SELECT), button);
        let hint = "Drag around nodes to select them, with Shift to add more (S). \
                    Click again to go back to turning the view.";
        if button.on_hover_text(hint).clicked() {
            self.selecting = !self.selecting;
        }
    }

    /// The rectangle being dragged.
    pub(super) fn draw_area(&self, painter: &egui::Painter) {
        let pointer = painter.ctx().input(|i| i.pointer.latest_pos());
        if let (Some(area), Some(to)) = (self.area, pointer) {
            let area = egui::Rect::from_two_pos(area.from, to);
            let line = egui::Stroke::new(1.0, egui::Color32::WHITE);
            painter.rect(
                area,
                0.0,
                egui::Color32::from_white_alpha(12),
                line,
                egui::StrokeKind::Inside,
            );
        }
    }

    /// The nodes in a part of the 3D view, also behind others. Without those that are
    /// hidden or faded.
    fn nodes_in(&self, area: egui::Rect, rect: egui::Rect) -> Vec<u32> {
        let Some(d) = &self.dataset else {
            return Vec::new();
        };
        let size = Vec2::new(rect.width(), rect.height());
        let eye = self.camera.eye();
        let is_globe = d.arrangement == Arrangement::Globe;
        let is_now = |n: u32| self.timeline.as_ref().is_none_or(|t| t.shows(n));
        let is_in = |n: &u32| {
            let place = d.place(*n);
            // There's no telling that the far side of the globe is in the rectangle too.
            if is_globe && place.dot(eye) < place.length_squared() {
                return false;
            }
            let at = self.camera.to_screen(place, size);
            at.is_some_and(|(at, _)| area.contains(rect.min + egui::vec2(at.x, at.y)))
        };
        (0..d.network.graph.node_count())
            .filter(|&n| d.is_shown(n) && is_now(n) && self.stands_out(n))
            .filter(is_in)
            .collect()
    }

    /// The middle of the selected nodes, and how far they reach from there. Hidden ones
    /// aren't anywhere.
    pub(super) fn middle(&self) -> Option<(Vec3, f32)> {
        let d = self.dataset.as_ref()?;
        let nodes = self.several.nodes.iter().filter(|&&n| d.is_shown(n));
        let places: Vec<Vec3> = nodes.map(|&n| d.place(n)).collect();
        let low = places.iter().copied().reduce(Vec3::min)?;
        let high = places.iter().copied().reduce(Vec3::max)?;
        let center = (low + high) / 2.0;
        let far = places.iter().map(|p| p.distance(center));
        Some((center, far.fold(0.0, f32::max)))
    }

    /// The most important things about the selected nodes, in a few lines.
    pub(super) fn several_brief(&self, ui: &mut egui::Ui) {
        let s = &self.several;
        let passing = s.nodes.iter().filter(|&&n| self.stands_out(n)).count();
        if passing < s.nodes.len() {
            ui.weak(format!("{} not filtered out", with_commas(passing as u64)));
        }
        let count = |n: usize| with_commas(n as u64);
        let (within, crossing) = (count(s.within), count(s.crossing));
        ui.label(format!("{within} links between them, {crossing} to others"));
        if s.shared.is_empty() {
            return;
        }
        ui.weak("All have:");
        let most = if self.card.open {
            s.shared.len()
        } else {
            MAX_DETAILS
        };
        for (name, value) in s.shared.iter().take(most) {
            let short: String = value.chars().take(MAX_DETAIL).collect();
            let text = egui::RichText::new(format!("{name}: {short}")).weak();
            ui.add(egui::Label::new(text).truncate())
                .on_hover_text(value);
        }
        if s.shared.len() > most {
            ui.weak(format!("and {} more", s.shared.len() - most));
        }
    }

    /// The same, with a list of the nodes.
    pub(super) fn several_section(&mut self, ui: &mut egui::Ui) {
        self.several_brief(ui);
        ui.add_space(6.0);
        let Some(d) = &self.dataset else { return };
        let nodes = &self.several.nodes;
        let (mut go, mut leave_out) = (None, None);
        panel::list(ui, "several", 260.0, |ui| {
            for &node in nodes.iter().take(MAX_LISTED) {
                ui.horizontal(|ui| {
                    if panel::close_button(ui, "Leave it out") {
                        leave_out = Some(node);
                    }
                    if ui.link(&d.network.names[node as usize]).clicked() {
                        go = Some(node);
                    }
                });
            }
            if nodes.len() > MAX_LISTED {
                let more = with_commas((nodes.len() - MAX_LISTED) as u64);
                ui.weak(format!("and {more} more"));
            }
        });
        if let Some(node) = leave_out {
            self.choose_more(&[node]);
        }
        if let Some(node) = go {
            self.go_to(node);
        }
    }

    /// Ways to filter by the selected nodes.
    pub(super) fn several_filters(&mut self, ui: &mut egui::Ui) {
        let Some(d) = &self.dataset else { return };
        let hint = "Fades everything else. Stays the same when you select others.";
        let mut only = None;
        ui.horizontal_wrapped(|ui| {
            if ui.button("Only these").on_hover_text(hint).clicked() {
                let names = self.several.nodes.iter();
                let names = names.map(|&n| d.network.names[n as usize].clone());
                only = Some(Pick::Chosen(names.collect()));
            }
            let has_links = self.several.within + self.several.crossing > 0;
            if d.directed_links() == 0 || !has_links {
                return;
            }
            let hint = "Fades everything else. Stays on while you select others.";
            for (word, toward) in [
                ("What they need", Toward::Needs),
                ("What needs them", Toward::NeededBy),
            ] {
                let pick = Pick::Near(toward);
                let is_on = self.tools.is_picked(&pick);
                let label = ui.selectable_label(is_on, word).on_hover_text(hint);
                if label.clicked() {
                    only = Some(pick);
                }
            }
        });
        if let Some(pick) = only {
            self.tools.pick(&pick);
        }
    }

    /// Pin each of the selected nodes, or the folder.
    pub(super) fn pin_selection(&mut self) {
        let spots = match self.chosen() {
            Some(what) => vec![what],
            None => self.several.nodes.iter().map(|&n| Spot::Node(n)).collect(),
        };
        for spot in spots {
            let pins = self.dataset.as_ref().map(|d| &d.pins);
            if pins.is_some_and(|p| p.on(spot).is_none()) {
                self.pin(spot);
            }
        }
    }

    /// Count links again, for another version or with other links.
    pub(super) fn count_again(&mut self) {
        if let Some(d) = self
            .dataset
            .as_ref()
            .filter(|_| !self.several.nodes.is_empty())
        {
            self.several = Several::new(std::mem::take(&mut self.several.nodes), &d.network);
        }
    }
}

#[cfg(test)]
mod tests {
    use da_core::{Column, Graph, Values};

    use super::*;

    #[test]
    fn adding_nodes_that_are_all_there_takes_them_out() {
        assert_eq!(combine(&[], &[3]), [3]);
        assert_eq!(combine(&[3], &[1]), [1, 3]);
        assert_eq!(combine(&[1, 3], &[3]), [1]);
        // Only some of them are there, so the rest joins.
        assert_eq!(combine(&[1, 3], &[3, 2]), [1, 2, 3]);
        assert_eq!(combine(&[1, 2, 3], &[3, 2]), [1]);
        assert_eq!(combine(&[1], &[1]), [0u32; 0]);
    }

    #[test]
    fn counts_links_and_finds_what_is_shared() {
        let text = |name: &str, values: [&str; 4]| Column {
            name: name.into(),
            values: Values::Text(values.to_vec().into()),
        };
        let network = Network::new(
            Graph::new(4, vec![[0, 1], [1, 0], [1, 2], [3, 0], [2, 3]]).unwrap(),
            ["a", "b", "c", "d"].map(String::from).to_vec(),
            vec![1.0; 5],
            vec![
                text("type", ["rs", "rs", "md", "rs"]),
                text("owner", ["x", "y", "x", "x"]),
                text("note", ["", "", "", "z"]),
            ],
        )
        .unwrap();
        let s = Several::new(vec![0, 1], &network);
        assert_eq!((s.within, s.crossing), (2, 2));
        assert_eq!(s.shared, [("type".into(), "rs".into())]);
        assert!(s.has(1) && !s.has(2));
    }
}
