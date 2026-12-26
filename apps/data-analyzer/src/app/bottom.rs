//! The panel at the bottom with its tabs, and the row to play with above it.

use eframe::egui;

use super::{App, scroll_both_ways};
use crate::app::tools::Tool;

/// Height of the overview in the row above the panel, in points.
const ROW_HEIGHT: f32 = 20.0;
/// Room in that row for what's shown now, so that the overview doesn't move about.
const NOW_WIDTH: f32 = 230.0;

/// What the panel at the bottom shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Tab {
    Network,
    #[default]
    Table,
    Graph,
    Timeline,
}

impl Tab {
    /// All of them, from left to right.
    pub const ALL: [Tab; 4] = [Tab::Network, Tab::Table, Tab::Graph, Tab::Timeline];

    pub fn title(self) -> &'static str {
        match self {
            Tab::Network => "Network",
            Tab::Table => "Table",
            Tab::Graph => "Node Graph",
            Tab::Timeline => "Timeline",
        }
    }
}

/// How the panel is shown.
#[derive(Clone, Copy, Debug)]
pub(super) struct Bottom {
    pub shown: bool,
    pub tab: Tab,
    /// Takes the place of the 3D view too.
    pub fills: bool,
}

impl Bottom {
    /// The tabs, to put in front of whatever else a tab has at its top.
    pub fn tabs(&mut self, ui: &mut egui::Ui) {
        for tab in Tab::ALL {
            ui.selectable_value(&mut self.tab, tab, tab.title());
        }
        ui.separator();
        let word = if self.fills { "Smaller" } else { "Larger" };
        let hint = "Fills the window, or brings back the 3D view";
        if ui.button(word).on_hover_text(hint).clicked() {
            self.fills = !self.fills;
        }
        ui.separator();
    }
}

impl App {
    /// Bring a tab into view.
    pub(super) fn show_tab(&mut self, tab: Tab) {
        self.bottom.tab = tab;
        self.bottom.shown = true;
    }

    /// What's in the panel.
    pub(super) fn bottom_contents(&mut self, ui: &mut egui::Ui) {
        ui.add_space(6.0);
        match self.bottom.tab {
            Tab::Table if self.table.is_some() => self.table(ui),
            Tab::Graph if self.dataset.is_some() => self.graph(ui),
            tab => {
                ui.horizontal(|ui| self.bottom.tabs(ui));
                ui.add_space(4.0);
                match tab {
                    _ if self.dataset.is_none() => {}
                    Tab::Network => self.network_tab(ui),
                    _ => self.timeline_tab(ui),
                }
            }
        }
    }

    /// What's open, its details and the pins, side by side.
    fn network_tab(&mut self, ui: &mut egui::Ui) {
        ui.columns_const(|[about, details, pins]| {
            column(about, "about", "This network", |ui| {
                self.network_section(ui)
            });
            column(details, "details", "Details of each node", |ui| {
                self.columns_section(ui);
            });
            column(pins, "pins", "Pins and notes", |ui| self.pins_section(ui));
        });
    }

    /// Playing versions or time, and comparing.
    fn timeline_tab(&mut self, ui: &mut egui::Ui) {
        let Some(d) = &self.dataset else { return };
        if d.versions.is_some() {
            if d.compared().is_none() {
                // All the room there is, until there's something to list beside it.
                scroll_both_ways(ui, |ui| self.version_controls(ui));
                return;
            }
            // Side by side, since there's more width than height.
            ui.columns_const(|[play, compare]| {
                play.push_id("play", |ui| {
                    scroll_both_ways(ui, |ui| self.version_controls(ui));
                });
                compare.push_id("compare", |ui| {
                    scroll_both_ways(ui, |ui| self.compare_section(ui));
                });
            });
        } else if self.timeline.is_some() {
            self.time_controls(ui);
        } else {
            ui.weak("There's nothing to play yet. That takes one of these:");
            ui.add_space(4.0);
            ui.label("Versions: open several files at once, or a file in a Git repository.");
            self.history_button(ui);
            ui.add_space(4.0);
            ui.label("Time: choose a date or number column for it.");
            if ui.button("Axes and Time").clicked() {
                self.show_tool(Tool::Axes);
            }
        }
    }

    /// Whether the slim row to play with is needed: when there's something to play, and
    /// the tab with all of it isn't showing.
    pub(super) fn has_play_row(&self) -> bool {
        let has_versions = self.dataset.as_ref().is_some_and(|d| d.versions.is_some());
        let has_tab = self.bottom.shown && self.bottom.tab == Tab::Timeline;
        (has_versions || self.timeline.is_some()) && !has_tab
    }

    /// The slim row to play with.
    pub(super) fn play_row(&mut self, ui: &mut egui::Ui) {
        ui.add_space(3.0);
        ui.horizontal(|ui| {
            let has_versions = self.dataset.as_ref().is_some_and(|d| d.versions.is_some());
            let now = if has_versions {
                self.version_play(ui);
                let versions = self.dataset.as_ref().and_then(|d| d.versions.as_ref());
                versions.map(|v| v.describe())
            } else {
                self.time_play(ui);
                self.timeline.as_ref().map(|t| t.describe())
            };
            let size = egui::vec2(NOW_WIDTH, ROW_HEIGHT);
            let left = egui::Layout::left_to_right(egui::Align::Center);
            ui.allocate_ui_with_layout(size, left, |ui| {
                ui.set_min_width(NOW_WIDTH);
                let now = egui::RichText::new(now.unwrap_or_default()).strong();
                ui.add(egui::Label::new(now).truncate());
            });
            if has_versions {
                self.version_track(ui, ROW_HEIGHT);
            } else {
                self.time_track(ui, ROW_HEIGHT);
            }
        });
        ui.add_space(3.0);
    }
}

/// One of the columns of a tab, which scrolls by itself.
fn column(ui: &mut egui::Ui, id: &str, title: &str, content: impl FnOnce(&mut egui::Ui)) {
    ui.label(egui::RichText::new(title).strong());
    egui::ScrollArea::both()
        .id_salt(id)
        .auto_shrink(false)
        .show(ui, content);
}
