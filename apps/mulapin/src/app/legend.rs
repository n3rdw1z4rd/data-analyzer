//! What the colors mean, in the tool that decides them.

use std::collections::HashMap;

use da_analysis::filter::{Appearance, ColorBy};
use eframe::egui;
use egui_snarl::NodeId;

use super::looks::Controls;
use super::{App, gradients};
use crate::color::{Coloring, FADED, Ramp};
use crate::dataset::Dataset;

/// Colors in the legend before it's opened.
const FEW_COLORS: usize = 6;
/// And once it is. A tool with hundreds would be too tall to use.
const MANY_COLORS: usize = 60;
/// Longer names are cut off in the legend.
const MAX_LEGEND: usize = 24;
/// How wide the names may go before the next line.
const WIDTH: f32 = 310.0;

/// What the colors of a tool mean.
#[derive(Default)]
pub(super) struct Legend {
    entries: Vec<Entry>,
    /// What a gradient runs from and to.
    ramp: Option<Ramp>,
    /// Whether other colors can be chosen. What's different between versions always has the
    /// same ones, as its links do.
    can_edit: bool,
}

/// What one color stands for.
struct Entry {
    name: String,
    /// What it's called in an [`Appearance`]: blank for all that have no color of their own.
    key: String,
    color: [u8; 3],
    /// Whether filters leave some of it.
    is_left: bool,
}

impl App {
    /// What each color stands for, for each tool that decides some. Those of which a filter
    /// leaves nothing are faded and come last.
    pub(super) fn legends(&self) -> HashMap<NodeId, Legend> {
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
            if let Some(is_left) = found.is_left.get_mut(group) {
                *is_left = true;
            }
        }
        let layers = self.tools.painted.iter().zip(&self.paint.layers).zip(found);
        let legends = layers.map(|((&id, coloring), found)| (id, self.legend(coloring, found)));
        legends.collect()
    }

    /// The legend of one tool.
    fn legend(&self, coloring: &Coloring, found: Found) -> Legend {
        let mut entries = Vec::new();
        let rest = match coloring.by_change {
            true => "the same",
            false => "others",
        };
        let names = coloring.groups.iter().map(String::as_str);
        let names = names.chain(coloring.others.then_some(rest));
        for (i, name) in names.enumerate() {
            // With versions, others may have it. Leaving it out would make tools change
            // their size all the time.
            let is_kept = found.is_there[i] || self.dataset.as_ref().is_some_and(has_versions);
            let is_left = found.is_left[i];
            if is_left || is_kept {
                entries.push(Entry {
                    name: name.into(),
                    key: coloring.groups.get(i).cloned().unwrap_or_default(),
                    color: coloring.of_group(i),
                    is_left,
                });
            }
        }
        // Rust: `false` sorts before `true`, and equals keep their order.
        entries.sort_by_key(|e| !e.is_left);
        Legend {
            entries,
            ramp: coloring.ramp.clone(),
            can_edit: !coloring.by_change,
        }
    }
}

fn has_versions(d: &Dataset) -> bool {
    d.versions.is_some()
}

/// Which colors of a tool there are among its nodes.
struct Found {
    is_there: Vec<bool>,
    /// Those that a filter leaves something of.
    is_left: Vec<bool>,
}

impl Found {
    fn new(coloring: &Coloring) -> Self {
        // One more for those without a color of their own.
        let none = vec![false; coloring.groups.len() + 1];
        Self {
            is_there: none.clone(),
            is_left: none,
        }
    }
}

impl Controls<'_> {
    /// What the colors of a tool mean. Shows the main ones until it's opened.
    /// Click a color to choose another.
    pub fn legend(&mut self, ui: &mut egui::Ui, node: NodeId, look: &mut Appearance) {
        let Some(legend) = self.legends.get(&node) else {
            return;
        };
        if let Some(ramp) = &legend.ramp {
            gradients::editor(ui, &mut look.gradient, ramp);
        }
        let can_edit = legend.can_edit;
        let legend = &legend.entries;
        if legend.is_empty() {
            return;
        }
        let column = match &look.color {
            ColorBy::Column(name) => name.clone(),
            _ => String::new(),
        };
        ui.set_max_width(WIDTH);
        let is_open = self.legends_open.contains(&node);
        let shown = match is_open {
            true => MANY_COLORS,
            false => FEW_COLORS,
        };
        ui.horizontal_wrapped(|ui| {
            for e in legend.iter().take(shown) {
                let mut short: String = e.name.chars().take(MAX_LEGEND).collect();
                if short.len() < e.name.len() {
                    short.push('…');
                }
                let text = entry(ui, if e.is_left { e.color } else { FADED }, &short);
                if !can_edit {
                    ui.label(text).on_hover_text(&e.name);
                    continue;
                }
                let label = egui::Label::new(text).sense(egui::Sense::click());
                let label = ui
                    .add(label)
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                let label = label.on_hover_text(format!("{}\nClick to change its color", e.name));
                egui::Popup::menu(&label)
                    // Its place in the list can change while it's open.
                    .id(ui.scope_id().with((node, "color of", &e.key)))
                    .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                    .show(|ui| choose_color(ui, e, &column, look));
            }
            let left_out = legend.len().saturating_sub(shown);
            if is_open && left_out > 0 {
                ui.weak(format!("and {left_out} more"));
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

/// Choosing the color of one entry, or going back to the usual one.
fn choose_color(ui: &mut egui::Ui, entry: &Entry, column: &str, look: &mut Appearance) {
    if let Some(color) = gradients::picker(ui, entry.color) {
        let chosen = look.chosen.entry(column.into()).or_default();
        chosen.insert(entry.key.clone(), color);
    }
    let Some(chosen) = look.chosen.get_mut(column) else {
        return;
    };
    let is_own = chosen.contains_key(&entry.key);
    if ui.add_enabled(is_own, egui::Button::new("Reset")).clicked() {
        chosen.remove(&entry.key);
        if chosen.is_empty() {
            look.chosen.remove(column);
        }
        ui.close();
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
