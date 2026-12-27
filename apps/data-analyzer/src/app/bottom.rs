//! The panel at the bottom with its tabs.

use eframe::egui;

use super::panel::{CORNER, corner_button};
use super::{App, scroll_both_ways};

/// What the panel at the bottom shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Tab {
    Network,
    Table,
    #[default]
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
    /// The tabs, to put in front of whatever else a tab has at its top, and a × at the
    /// end of the line.
    pub fn tabs(&mut self, ui: &mut egui::Ui) {
        // First, so that the rest of the line leaves room for it.
        let area = ui.max_rect();
        let hint = "Close it. View > Bottom Panel brings it back.";
        if corner_button(ui, area, hint) {
            self.shown = false;
        }
        ui.set_max_width(area.width() - CORNER);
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
        if d.several_versions().is_some() {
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
            ui.label(
                "A 4th axis: choose a date or number column for it. A To Time box reads dates in text.",
            );
            if ui.button("4th Axis").clicked() {
                self.boxes.add_fourth_axis();
                self.show_tab(Tab::Graph);
            }
        }
    }

    /// Which version or moment is shown, as a way to where that's changed.
    pub(super) fn moment_status(&mut self, ui: &mut egui::Ui) {
        let versions = self.dataset.as_ref().and_then(|d| d.several_versions());
        let now = match (versions, &self.timeline) {
            (Some(v), _) => v.describe(),
            (_, Some(t)) => t.describe(),
            _ => return,
        };
        ui.weak("·");
        if ui
            .small_button(now)
            .on_hover_text("Show the timeline")
            .clicked()
        {
            self.show_tab(Tab::Timeline);
        }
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
