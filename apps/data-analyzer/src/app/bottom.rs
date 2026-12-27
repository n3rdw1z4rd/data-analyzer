//! The panel at the bottom with its tabs.

use eframe::egui;

use super::App;
use super::panel::{CORNER, corner_button};

/// What the panel at the bottom shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Tab {
    Network,
    Table,
    #[default]
    Graph,
}

impl Tab {
    /// All of them, from left to right.
    pub const ALL: [Tab; 3] = [Tab::Network, Tab::Table, Tab::Graph];

    pub fn title(self) -> &'static str {
        match self {
            Tab::Network => "Network",
            Tab::Table => "Table",
            Tab::Graph => "Node Graph",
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
                if tab == Tab::Network && self.dataset.is_some() {
                    self.network_tab(ui);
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
            .on_hover_text("Show the 4th Axis box")
            .clicked()
        {
            self.boxes.add_fourth_axis();
            self.show_tab(Tab::Graph);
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
