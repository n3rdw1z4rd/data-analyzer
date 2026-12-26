//! Finding what doesn't fit, and the lists of what was found.

use da_core::{Kind as Holds, Values};
use eframe::egui;

use super::finding::{Kind, What};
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
    /// The column whose groups to compare with: what was chosen, or else the
    /// communities, or else the first with groups.
    fn odd_groups(&self) -> Option<usize> {
        let d = self.dataset.as_ref()?;
        let communities = d.groups.as_ref().map(|g| g.column);
        let first = d.summaries.iter().position(|s| s.kind == Holds::Category);
        self.odd_by.or(communities).or(first)
    }

    /// Controls to find what doesn't fit, and what was found.
    pub(super) fn odd_section(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let by = self.odd_groups();
        let Some(d) = &self.dataset else { return };
        if d.draw_links.is_empty() {
            ui.weak("This compares links, and there are none yet.");
            return;
        }
        let Some(by) = by else {
            ui.weak("This compares groups. Find communities first.");
            return;
        };
        let columns = &d.network.columns;
        let communities = d.groups.as_ref().map(|g| g.column);
        let old = d.oddities.clone();
        let mut chosen = by;
        ui.add_enabled_ui(self.can_find(), |ui| {
            ui.label("Groups");
            egui::ComboBox::from_id_salt("groups")
                .selected_text(&columns[by].name)
                .show_ui(ui, |ui| {
                    for (i, column) in columns.iter().enumerate() {
                        let is_groups = d.summaries[i].kind == Holds::Category;
                        let is_text = matches!(column.values, Values::Text(_));
                        if is_text && (is_groups || communities == Some(i)) {
                            ui.selectable_value(&mut chosen, i, &column.name);
                        }
                    }
                });
        });
        if !self.finding.progress(ui, Kind::Odd) {
            let button = egui::Button::new("Find odd ones");
            let hint = "Links between groups that otherwise hardly touch, and nodes that don't \
                        behave like the rest of their group";
            if ui
                .add_enabled(self.can_find(), button)
                .on_hover_text(hint)
                .clicked()
            {
                self.find(
                    &ctx,
                    Kind::Odd,
                    1,
                    move |network, _| Some(search(network, by)),
                    move |network, odd| What::Odd(Oddities::add(network, old.as_ref(), odd, by)),
                );
            }
        }
        if chosen != by {
            self.odd_by = Some(chosen);
        }
        self.odd_found(ui);
    }

    /// The lists, and a click to go to a node.
    fn odd_found(&mut self, ui: &mut egui::Ui) {
        let Some(d) = &self.dataset else { return };
        let Some(found) = &d.oddities else { return };
        let network = &d.network;
        if found.outdated {
            let warning = ui.visuals().warn_fg_color;
            ui.colored_label(
                warning,
                "Links or groups have changed since. Find them again.",
            );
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
