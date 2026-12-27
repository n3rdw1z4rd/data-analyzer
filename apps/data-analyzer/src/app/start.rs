//! The box that everything begins with: what's open, and how it was read.

use da_analysis::filter::Start;
use da_io::{Rows, TableChoice};
use eframe::egui;

use super::App;
use super::looks::{Controls, Wish};
use super::panel;
use super::rule::count_of;
use crate::dataset::{Arrangement, Source};
use crate::pins::Spot;

/// How wide the box is, so that a long title doesn't stretch it.
const WIDTH: f32 = 210.0;

/// What one of the outputs is called.
pub(super) fn name_of(start: Start) -> &'static str {
    match start {
        Start::Everything => "Everything",
        Start::Selection => "Selection",
        Start::Pins => "Pins",
    }
}

impl Controls<'_> {
    /// What's open, and what can be changed about it.
    pub fn start(&mut self, ui: &mut egui::Ui) {
        let d = self.dataset;
        ui.set_max_width(WIDTH);
        let title = egui::RichText::new(&d.title).strong();
        ui.add(egui::Label::new(title).truncate());
        self.table_choice(ui);
        if d.in_git.is_some() && d.versions.is_none() {
            let button = ui.add_enabled(!self.busy, egui::Button::new("Load its history"));
            let hint = "Reads every version of this file from its Git repository";
            if button.on_hover_text(hint).clicked() {
                self.wish = Some(Wish::LoadHistory);
            }
        }
        if let Some(rule) = &d.rule {
            let made = count_of(d.draw_links.len() - rule.from, "link");
            ui.add(egui::Label::new(format!("{made} from your rule")).truncate())
                .on_hover_text(&rule.text);
            let button = egui::Button::new("Remove these links");
            if ui.add_enabled(!self.busy, button).clicked() {
                self.wish = Some(Wish::RemoveRuleLinks);
            }
        }
        if d.arrangement == Arrangement::Scattered {
            ui.weak("Scattered at random")
                .on_hover_text("There are no links or coordinates to place nodes by");
        }
    }

    /// For tables, which one it is and what each row is. Changing that reads the file again.
    fn table_choice(&mut self, ui: &mut egui::Ui) {
        let d = self.dataset;
        let Some((path, rows)) = &d.table else { return };
        let mut other = None;
        if let Some(tables) = d.tables.as_ref().filter(|t| t.names.len() > 1) {
            let mut at = tables.chosen;
            ui.add_enabled_ui(!self.busy, |ui| {
                ui.horizontal(|ui| {
                    ui.label(format!("This {}", tables.what));
                    egui::ComboBox::from_id_salt("which table")
                        .selected_text(&tables.names[at])
                        .truncate()
                        .show_ui(ui, |ui| {
                            for (i, name) in tables.names.iter().enumerate() {
                                ui.selectable_value(&mut at, i, name);
                            }
                        });
                });
            });
            other = (at != tables.chosen).then(|| tables.names[at].clone());
        }
        let mut choice = d.table_choice();
        let word = |rows| match rows {
            Rows::Links => "a link",
            Rows::Nodes => "a node",
        };
        let mut chosen = *rows;
        ui.add_enabled_ui(!self.busy, |ui| {
            ui.horizontal(|ui| {
                ui.label("Each row is");
                egui::ComboBox::from_id_salt("each row is")
                    .selected_text(word(*rows))
                    .show_ui(ui, |ui| {
                        for choice in [Rows::Links, Rows::Nodes] {
                            ui.selectable_value(&mut chosen, choice, word(choice));
                        }
                    });
            });
        });
        if other.is_some() {
            // What its rows are is up to that table.
            choice = TableChoice {
                rows: None,
                name: other,
            };
        } else if chosen != *rows {
            choice.rows = Some(chosen);
        } else {
            return;
        }
        self.wish = Some(Wish::Load(Source::Table(path.clone(), choice)));
    }
}

impl App {
    /// The selected nodes: one, several, those in a folder, or none.
    pub(super) fn selected_nodes(&self) -> Vec<u32> {
        match &self.container {
            Some(c) => c.files.clone(),
            None if self.several.nodes.is_empty() => self.selected.into_iter().collect(),
            None => self.several.nodes.clone(),
        }
    }

    /// The nodes with a pin, in order. A folder stands for all files in it.
    pub(super) fn pinned_nodes(&self) -> Vec<u32> {
        let Some(d) = &self.dataset else {
            return Vec::new();
        };
        let nodes = d.pins.list().iter().flat_map(|p| match p.spot {
            Spot::Node(n) => vec![n],
            Spot::Link(_) => Vec::new(),
            Spot::Folder(folder) => d.files.as_ref().map_or(Vec::new(), |files| {
                files.container(folder, &d.absent, &[]).files
            }),
        });
        let mut nodes: Vec<u32> = nodes.collect();
        nodes.sort_unstable();
        nodes.dedup();
        nodes
    }

    /// What looked wrong in the file.
    pub(super) fn problems_list(&self, ui: &mut egui::Ui) {
        let Some(d) = &self.dataset else { return };
        let p = &d.problems;
        panel::list(ui, "problems", ui.available_height(), |ui| {
            for message in &p.messages {
                ui.label(message);
            }
            if p.count > p.messages.len() {
                ui.weak(format!("and {} more", p.count - p.messages.len()));
            }
        });
    }
}
