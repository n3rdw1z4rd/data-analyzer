//! Finding what doesn't fit, and the lists of what was found.

use da_analysis::filter::Analysis;
use eframe::egui;

use super::analyses::Nodes;
use super::finding::{Kind, Task, What};
use super::rule::with_commas;
use super::{App, panel};
use crate::oddities::{Oddities, search};
use crate::pins::Spot;

/// Most lines in each list.
const MAX_LISTED: usize = 100;
/// Most odd links described for one node.
const MAX_REASONS: usize = 5;

/// Which list is showing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum List {
    Links,
    Nodes,
}

impl App {
    /// Start looking for what doesn't fit the groups in a column, among some nodes.
    pub(super) fn find_odd(
        &mut self,
        ctx: &egui::Context,
        within: Nodes,
        by_itself: bool,
        by: usize,
    ) {
        let old = self.dataset.as_ref().and_then(|d| d.oddities.clone());
        let task = Task {
            kind: Kind::Tool(Analysis::Odd),
            steps: 1,
            within,
            by_itself,
        };
        self.find(
            ctx,
            task,
            move |network, _| Some(search(network, by)),
            move |network, odd| What::Odd(Oddities::add(network, old.as_ref(), odd, by)),
        );
    }

    /// The lists, and a click to go to a node.
    pub(super) fn odd_found(&mut self, ui: &mut egui::Ui) {
        let Some(d) = &self.dataset else { return };
        let Some(found) = &d.oddities else { return };
        let network = &d.network;
        // These would be about links that may be gone.
        if found.outdated {
            return;
        }
        let (links, nodes) = (&found.odd.links, &found.odd.nodes);
        ui.horizontal(|ui| {
            for (list, title, count) in [
                (List::Links, "Links", links.len()),
                (List::Nodes, "Nodes", nodes.len()),
            ] {
                let title = format!("{title} ({})", with_commas(count as u64));
                ui.selectable_value(&mut self.odd_list, list, title);
            }
        });
        let by = &network.columns[found.by].name;
        ui.weak(match self.odd_list {
            List::Links => format!("Between groups by {by} that otherwise hardly touch."),
            List::Nodes => format!("Linked outside their group by {by} far more than the rest."),
        });
        let name = |n: u32| network.names[n as usize].as_str();
        // What to show on each line, why, and where a click goes.
        let lines: Vec<(String, String, u32)> = match self.odd_list {
            List::Links => {
                let line = |l: &da_analysis::odd::OddLink| {
                    let [a, b] = l.ends;
                    (
                        format!("{} – {}", name(a), name(b)),
                        found.why_link(network, l),
                        a,
                    )
                };
                links.iter().take(MAX_LISTED).map(line).collect()
            }
            List::Nodes => {
                let line = |n: &da_analysis::odd::OddNode| {
                    (name(n.node).to_string(), found.why_node(network, n), n.node)
                };
                nodes.iter().take(MAX_LISTED).map(line).collect()
            }
        };
        if lines.is_empty() {
            ui.label("None: nothing stands out from chance.");
            return;
        }
        let hint = "Even if only chance were at work, about 1 in 20 of these could be here by \
                    luck. And there may be good reasons for the rest. Most surprising first.";
        ui.weak("Leads to check, not verdicts.").on_hover_text(hint);
        let mut go_to = None;
        panel::tall_list(ui, "odd", |ui| {
            for (title, why, node) in &lines {
                let is_selected = self.selected == Some(*node);
                let line =
                    ui.selectable_label(is_selected, panel::line(title, self.stands_out(*node)));
                if line.on_hover_text(why).clicked() {
                    go_to = Some(*node);
                }
            }
            let all = match self.odd_list {
                List::Links => links.len(),
                List::Nodes => nodes.len(),
            };
            if all > lines.len() {
                let more = with_commas((all - lines.len()) as u64);
                ui.weak(format!("and {more} more, in the table"));
            }
        });
        if let Some(node) = go_to {
            self.go_to(node);
        }
    }

    /// Why the selected node or its links don't fit, if they don't.
    pub(super) fn node_odd(&mut self, ui: &mut egui::Ui, node: u32) {
        let Some(d) = &mut self.dataset else { return };
        let Some(found) = d.oddities.as_ref().filter(|o| !o.outdated) else {
            return;
        };
        let network = &d.network;
        let warning = ui.visuals().warn_fg_color;
        if let Some(why) = found.about(network, node) {
            ui.colored_label(warning, "Odd node");
            ui.label(why);
        }
        let (mut go_to, mut pin) = (None, None);
        for link in found.links_of(node).take(MAX_REASONS) {
            let [a, b] = link.ends;
            let other = if a == node { b } else { a };
            ui.horizontal_wrapped(|ui| {
                ui.colored_label(warning, "Odd link to");
                if ui.link(&network.names[other as usize]).clicked() {
                    go_to = Some(other);
                }
                let spot = Spot::link(link.ends);
                if d.pins.on(spot).is_none() && ui.small_button("Pin").clicked() {
                    pin = Some((spot, found.why_link(network, link)));
                }
            });
            ui.label(found.why_link(network, link));
        }
        let more = found.links_of(node).count().saturating_sub(MAX_REASONS);
        if more > 0 {
            ui.weak(format!("and {more} more odd links"));
        }
        if let Some((spot, why)) = pin {
            d.pins.add(spot, why);
        }
        if let Some(other) = go_to {
            self.go_to(other);
        }
    }
}
