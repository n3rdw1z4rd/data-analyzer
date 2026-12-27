//! What the colors mean, in the box that decides them.

use std::collections::HashMap;

use eframe::egui;
use egui_snarl::NodeId;

use super::App;
use super::looks::Controls;
use crate::color::{Coloring, FADED};
use crate::dataset::Dataset;

/// Colors in the legend before it's opened.
const FEW_COLORS: usize = 6;
/// Longer names are cut off in the legend.
const MAX_LEGEND: usize = 24;
/// How wide the names may go before the next line.
const WIDTH: f32 = 310.0;

/// A name, and its color.
pub(super) type Entry = (String, [u8; 3]);

impl App {
    /// What each color stands for, for each box that decides some. Those of which a filter
    /// leaves nothing are faded and come last.
    pub(super) fn legends(&self) -> HashMap<NodeId, Vec<Entry>> {
        let (Some(d), Some(table)) = (&self.dataset, &self.table) else {
            return HashMap::new();
        };
        let mut found: Vec<Found> = self.paint.layers.iter().map(Found::new).collect();
        for node in 0..d.network.graph.node_count() {
            let Some(layer) = self.paint.layer_of(node) else {
                continue;
            };
            let group = self.paint.layers[layer].group_of(node);
            let found = &mut found[layer];
            if let Some(is_there) = found.is_there.get_mut(group) {
                *is_there = true;
            }
            if !d.is_shown(node) || !table.finds(node) {
                continue;
            }
            match d.effect.colors.get(node as usize).copied().flatten() {
                Some(color) if found.given.contains(&color) => {}
                Some(color) => found.given.push(color),
                None => {
                    if let Some(is_left) = found.is_left.get_mut(group) {
                        *is_left = true;
                    }
                }
            }
        }
        let layers = self.boxes.painted.iter().zip(&self.paint.layers).zip(found);
        let legends = layers.map(|((&id, coloring), found)| (id, self.legend(coloring, found)));
        legends.collect()
    }

    /// The legend of one box.
    fn legend(&self, coloring: &Coloring, found: Found) -> Vec<Entry> {
        let mut left: Vec<Entry> = Vec::new();
        left.extend(found.given.iter().map(|&c| (self.boxes.color_name(c), c)));
        let mut faded = Vec::new();
        let rest = match coloring.by_change {
            true => "the same",
            false => "others",
        };
        let names = coloring.groups.iter().map(String::as_str);
        let names = names.chain(coloring.others.then_some(rest));
        for (i, name) in names.enumerate() {
            // With versions, others may have it. Leaving it out would make boxes change
            // their size all the time.
            let is_kept = found.is_there[i] || self.dataset.as_ref().is_some_and(has_versions);
            match found.is_left[i] {
                true => left.push((name.into(), coloring.of_group(i))),
                false if is_kept => faded.push((name.into(), FADED)),
                false => {}
            }
        }
        left.extend(faded);
        left
    }
}

fn has_versions(d: &Dataset) -> bool {
    d.versions.is_some()
}

/// Which colors of a box there are among its nodes.
struct Found {
    is_there: Vec<bool>,
    /// Those that a filter leaves something of.
    is_left: Vec<bool>,
    /// Colors that other boxes gave to its nodes.
    given: Vec<[u8; 3]>,
}

impl Found {
    fn new(coloring: &Coloring) -> Self {
        // One more for those without a color of their own.
        let none = vec![false; coloring.groups.len() + 1];
        Self {
            is_there: none.clone(),
            is_left: none,
            given: Vec::new(),
        }
    }
}

impl Controls<'_> {
    /// What the colors of a box mean. Shows the main ones until it's opened.
    pub fn legend(&mut self, ui: &mut egui::Ui, node: NodeId) {
        let Some(legend) = self.legends.get(&node).filter(|l| !l.is_empty()) else {
            return;
        };
        ui.set_max_width(WIDTH);
        let is_open = self.legends_open.contains(&node);
        let shown = match is_open {
            true => legend.len(),
            false => FEW_COLORS,
        };
        ui.horizontal_wrapped(|ui| {
            for (name, color) in legend.iter().take(shown) {
                let mut short: String = name.chars().take(MAX_LEGEND).collect();
                if short.len() < name.len() {
                    short.push('…');
                }
                ui.label(entry(ui, *color, &short)).on_hover_text(name);
            }
        });
        let more = legend.len().saturating_sub(FEW_COLORS);
        if more > 0 {
            let word = match is_open {
                true => "Less".to_string(),
                false => format!("{more} more"),
            };
            if ui.small_button(word).clicked() {
                match is_open {
                    true => self.legends_open.remove(&node),
                    false => self.legends_open.insert(node),
                };
            }
        }
    }
}

/// A colored dot and a name, as one piece of text so that a line can't break
/// between them.
fn entry(ui: &egui::Ui, [r, g, b]: [u8; 3], name: &str) -> egui::text::LayoutJob {
    let font = egui::TextStyle::Body.resolve(ui.style());
    let format = |color| egui::TextFormat::simple(font.clone(), color);
    let mut text = egui::text::LayoutJob::default();
    text.append("●", 0.0, format(egui::Color32::from_rgb(r, g, b)));
    // This kind of space doesn't allow a break either.
    let name = format!("\u{a0}{}", name.replace(' ', "\u{a0}"));
    let words = match [r, g, b] {
        FADED => ui.visuals().weak_text_color(),
        _ => ui.visuals().text_color(),
    };
    text.append(&name, 0.0, format(words));
    text
}
