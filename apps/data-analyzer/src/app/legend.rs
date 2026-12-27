//! What the colours mean, in the box that decides them.

use da_analysis::filter::Effect;
use eframe::egui;

use super::App;
use super::looks::Controls;
use crate::colour::FADED;

/// Colours in the legend before it's opened.
const FEW_COLOURS: usize = 6;
/// Longer names are cut off in the legend.
const MAX_LEGEND: usize = 24;
/// How wide the names may go before the next line.
const WIDTH: f32 = 310.0;

/// A name, and its colour.
pub(super) type Entry = (String, [u8; 3]);

impl App {
    /// What each colour stands for. Those of which a filter leaves nothing are faded and
    /// come last.
    pub(super) fn legend_entries(&self) -> Vec<(String, [u8; 3])> {
        let colouring = &self.colouring;
        let mut entries: Vec<(String, [u8; 3])> = (colouring.groups.iter())
            .enumerate()
            .map(|(i, group)| (group.clone(), colouring.of_group(i)))
            .collect();
        if colouring.others {
            let rest = match colouring.by_change {
                true => "the same",
                false => "others",
            };
            entries.push((rest.into(), colouring.of_group(colouring.groups.len())));
        }
        let (Some(d), Some(table)) = (&self.dataset, &self.table) else {
            return entries;
        };
        if !table.is_searching() && d.effect == Effect::default() {
            return entries;
        }
        // Which of them can still be seen, and colours that the node graph gave.
        let mut is_left = vec![false; entries.len()];
        let mut given: Vec<[u8; 3]> = Vec::new();
        for node in 0..d.network.graph.node_count() {
            if !d.is_shown(node) || !table.finds(node) {
                continue;
            }
            match d.effect.colours.get(node as usize).copied().flatten() {
                Some(colour) if given.contains(&colour) => {}
                Some(colour) => given.push(colour),
                None => {
                    if let Some(is_left) = is_left.get_mut(colouring.group_of(node)) {
                        *is_left = true;
                    }
                }
            }
        }
        let mut faded = Vec::new();
        let mut left = Vec::new();
        left.extend(given.into_iter().map(|c| (self.boxes.colour_name(c), c)));
        for ((name, colour), is_left) in entries.into_iter().zip(is_left) {
            match is_left {
                true => left.push((name, colour)),
                false => faded.push((name, FADED)),
            }
        }
        left.extend(faded);
        left
    }
}

impl Controls<'_> {
    /// What the colours mean. Shows the main ones until it's opened.
    pub fn legend(&mut self, ui: &mut egui::Ui) {
        if self.legend.is_empty() {
            return;
        }
        ui.set_max_width(WIDTH);
        let shown = match self.legend_open {
            true => self.legend.len(),
            false => FEW_COLOURS,
        };
        ui.horizontal_wrapped(|ui| {
            for (name, colour) in self.legend.iter().take(shown) {
                let mut short: String = name.chars().take(MAX_LEGEND).collect();
                if short.len() < name.len() {
                    short.push('…');
                }
                ui.label(entry(ui, *colour, &short)).on_hover_text(name);
            }
        });
        let more = self.legend.len().saturating_sub(FEW_COLOURS);
        if more > 0 {
            let word = match self.legend_open {
                true => "Less".to_string(),
                false => format!("{more} more"),
            };
            if ui.small_button(word).clicked() {
                self.legend_open = !self.legend_open;
            }
        }
    }
}

/// A coloured dot and a name, as one piece of text so that a line can't break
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
