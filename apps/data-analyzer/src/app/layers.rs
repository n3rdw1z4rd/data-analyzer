//! Finding dependency layers, the lists of what was found, and showing what a
//! node needs or what needs it.

use da_analysis::axes::Part;
use da_analysis::layers::{Dependencies, Toward};
use da_core::Graph;
use eframe::egui;

use super::finding::{Kind, What};
use super::rule::with_commas;
use super::{App, panel};
use crate::dataset::Along;
use crate::dependencies::{Layering, title};
use crate::table::Only;

/// Most circles listed.
const MAX_CYCLES: usize = 50;

/// Which list is showing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum List {
    NeededBy,
    Needs,
    Cycles,
}

impl List {
    const ALL: [Self; 3] = [Self::NeededBy, Self::Needs, Self::Cycles];

    fn title(self) -> &'static str {
        match self {
            Self::NeededBy => "Needed by",
            Self::Needs => "Needs",
            Self::Cycles => "Circles",
        }
    }

    /// What the numbers mean.
    fn about(self) -> &'static str {
        match self {
            Self::NeededBy => "How many nodes need each, directly or through others.",
            Self::Needs => "How many nodes each needs, directly or through others.",
            Self::Cycles => "Nodes that all need each other. Click to show only those.",
        }
    }
}

/// What a click on a line of a list does.
enum Click {
    GoTo(u32),
    /// Show only this circle, or everyone again.
    Cycle(usize),
}

impl App {
    /// Controls to find layers, and what was found.
    pub(super) fn layers_section(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let Some(d) = &self.dataset else { return };
        let links = d.file_links();
        if links == 0 {
            ui.weak("Layers need links with a direction. Those from your own rule have none, nor do files that change together.");
            return;
        }
        let old = d.layering.clone();
        ui.add_enabled_ui(self.can_find(), |ui| {
            ui.label("A link leads to");
            egui::ComboBox::from_id_salt("a link leads to")
                .selected_text(points_to(self.links_reversed))
                .show_ui(ui, |ui| {
                    for reversed in [false, true] {
                        let text = points_to(reversed);
                        ui.selectable_value(&mut self.links_reversed, reversed, text);
                    }
                });
        });
        if !self.finding.progress(ui, Kind::Layers) {
            let button = egui::Button::new("Find layers");
            let hint = "What depends on what, from the ground up";
            if ui
                .add_enabled(self.can_find(), button)
                .on_hover_text(hint)
                .clicked()
            {
                let reversed = self.links_reversed;
                // Rust: a function, because a closure would settle on one lifetime for
                // `graph`, and this is used with two.
                fn all(graph: &Graph, links: usize, reversed: bool) -> Dependencies<'_> {
                    Dependencies {
                        graph,
                        links,
                        reversed,
                    }
                }
                let steps = all(&d.network.graph, links, reversed).steps();
                self.find(
                    &ctx,
                    Kind::Layers,
                    steps,
                    move |network, step| all(&network.graph, links, reversed).layers(step),
                    move |network, found| {
                        What::Layers(Layering::add(network, old.as_ref(), found, reversed))
                    },
                );
            }
        }
        self.layers_found(ui, &ctx);
    }

    /// The lists, with a click to go to a node or show a circle.
    fn layers_found(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let Some(d) = &self.dataset else { return };
        let Some(layering) = &d.layering else { return };
        if layering.outdated {
            let text = "These are for another version. Find layers again for this one.";
            ui.colored_label(ui.visuals().warn_fg_color, text);
        }
        let network = &d.network;
        let (count, nodes) = (layering.count, with_commas(layering.nodes as u64));
        let plural = if count == 1 { "" } else { "s" };
        ui.weak(format!("{count} layer{plural}, with {nodes} nodes."));
        if layering.is_mostly_circular() {
            let text = "Most of it goes in one circle, so there's hardly any order to find.";
            ui.colored_label(ui.visuals().warn_fg_color, text);
        }
        let hint = "Height becomes the layer: what needs nothing is at the bottom";
        let button = ui.add_enabled(!self.busy(), egui::Button::new("Arrange in layers"));
        let arrange = button.on_hover_text(hint).clicked();
        ui.horizontal(|ui| {
            for list in List::ALL {
                ui.selectable_value(&mut self.layer_list, list, list.title());
            }
        });
        let list = self.layer_list;
        ui.weak(list.about());

        let name = |n: u32| network.names[n as usize].as_str();
        // What to show on each line, what a click does, and whether it's chosen.
        type Line = (String, String, Click, bool);
        let of_column = |nodes: &[u32], column: usize| -> Vec<Line> {
            let values = &network.columns[column].values;
            let is_chosen = |n| self.selected == Some(n);
            let line = |&n: &u32| (name(n).into(), values.show(n), Click::GoTo(n), is_chosen(n));
            nodes.iter().map(line).collect()
        };
        let only = self.table.as_ref().and_then(|t| t.only.as_ref());
        let is_shown = |i: usize| matches!(only, Some(Only::Cycle(shown, _)) if *shown == i);
        let lines: Vec<Line> = match list {
            List::NeededBy => of_column(&layering.most_needed, layering.columns[2]),
            List::Needs => of_column(&layering.neediest, layering.columns[1]),
            List::Cycles => {
                let shown = layering.cycles.iter().take(MAX_CYCLES).enumerate();
                let line = |(i, cycle): (usize, &Vec<u32>)| {
                    let names: Vec<&str> = cycle.iter().take(4).map(|&n| name(n)).collect();
                    let size = with_commas(cycle.len() as u64);
                    (names.join(", "), size, Click::Cycle(i), is_shown(i))
                };
                shown.map(line).collect()
            }
        };
        let mut clicked = None;
        if lines.is_empty() {
            ui.label(match layering.outdated {
                true => "Not known for this version.",
                false => "None: nothing goes in circles.",
            });
        }
        // Numbers go first, all as wide as the longest, so they stay in view.
        let width = lines.iter().map(|l| l.1.len()).max().unwrap_or(0);
        panel::tall_list(ui, "layers", |ui| {
            for (title, value, click, is_chosen) in lines {
                ui.horizontal(|ui| {
                    ui.weak(format!("{value:>width$}"));
                    if ui.selectable_label(is_chosen, title).clicked() {
                        clicked = Some((click, is_chosen));
                    }
                });
            }
            if list == List::Cycles && layering.cycles.len() > MAX_CYCLES {
                let more = with_commas((layering.cycles.len() - MAX_CYCLES) as u64);
                ui.weak(format!("and {more} more"));
            }
        });

        match clicked {
            Some((Click::GoTo(node), _)) => self.go_to(node),
            Some((Click::Cycle(i), was_shown)) => {
                let mut nodes = vec![false; network.names.len()];
                layering.cycles[i]
                    .iter()
                    .for_each(|&n| nodes[n as usize] = true);
                self.show_only((!was_shown).then_some(Only::Cycle(i, nodes)));
            }
            None => {}
        }
        if arrange {
            self.arrange_in_layers(ctx);
        }
    }

    /// Stack the nodes by layer. Returns whether there were any layers.
    pub(super) fn arrange_in_layers(&mut self, ctx: &egui::Context) -> bool {
        let layering = self.dataset.as_ref().and_then(|d| d.layering.as_ref());
        let Some(layering) = layering.filter(|l| !l.outdated) else {
            return false;
        };
        let layer = Along::Column {
            column: layering.columns[0],
            part: Part::Whole,
            log: false,
        };
        self.arrange_on_axes(ctx, [Along::Links, layer, Along::Links]);
        true
    }

    /// Fade every node but these, or bring all back.
    pub(super) fn show_only(&mut self, only: Option<Only>) {
        self.reach = None;
        self.set_only(only);
    }

    fn set_only(&mut self, only: Option<Only>) {
        if let (Some(d), Some(table)) = (&self.dataset, &mut self.table) {
            table.only = only;
            table.update(&d.network);
        }
        self.recolour();
    }

    /// What the selected node needs and what needs it, with buttons to show those.
    pub(super) fn node_layer(&mut self, ui: &mut egui::Ui, node: u32) {
        let Some(d) = &self.dataset else { return };
        let Some(layering) = &d.layering else { return };
        let (needs, needed_by) = if layering.outdated {
            // The numbers are for another version, but following links is still fine.
            let graph = &d.network.graph;
            let (out, back) = (graph.outgoing(node).len(), graph.incoming(node).len());
            let (needs, needed_by) = match layering.reversed {
                false => (out, back),
                true => (back, out),
            };
            (needs as u32, needed_by as u32)
        } else {
            let Some((layer, needs, needed_by)) = layering.about(&d.network, node) else {
                return;
            };
            let count = |n: u32| with_commas(n as u64);
            ui.label(format!(
                "Layer {layer}. Needs {}, and {} need it, directly or through others.",
                count(needs),
                count(needed_by)
            ));
            (needs, needed_by)
        };
        let before = self.reach;
        ui.horizontal(|ui| {
            for (toward, count) in [(Toward::Needs, needs), (Toward::NeededBy, needed_by)] {
                let is_on = self.reach == Some(toward);
                let button = egui::Button::selectable(is_on, title(toward));
                let hint = "Shows only those. Stays on while you go from node to node.";
                if ui
                    .add_enabled(is_on || count > 0, button)
                    .on_hover_text(hint)
                    .clicked()
                {
                    self.reach = (!is_on).then_some(toward);
                }
            }
        });
        if self.reach != before {
            if self.reach.is_none() {
                self.set_only(None);
            } else {
                self.follow_reach();
            }
        }
    }

    /// Show what the selected node needs, or what needs it, if that's asked for.
    pub(super) fn follow_reach(&mut self) {
        let Some(toward) = self.reach else { return };
        let Some(d) = &self.dataset else { return };
        let (Some(node), Some(layering)) = (self.selected, &d.layering) else {
            self.show_only(None);
            return;
        };
        let all = layering.dependencies(&d.network, d.file_links());
        let mut nodes = all.reach(node, toward);
        nodes[node as usize] = true;
        self.set_only(Some(Only::Reach(nodes)));
    }
}

/// Which way links point, in words.
fn points_to(reversed: bool) -> &'static str {
    match reversed {
        false => "what's needed",
        true => "what needs it",
    }
}
