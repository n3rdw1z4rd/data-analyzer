//! The slim bars: how things look at the top, and what's going on at the bottom.

use eframe::egui;

use super::App;
use super::bottom::Tab;
use super::rule::with_commas;
use crate::dataset::{Along, Arrangement, Dataset};
use crate::jobs::LayoutJob;

impl App {
    /// What's changed often: sizes and links.
    pub(super) fn look_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            // Otherwise the legend has it.
            if !self.show_legend {
                self.colour_choice(ui);
            }
            self.size_choice(ui);
            self.wires_choice(ui);
            ui.label("% of links");
            ui.add(egui::Slider::new(&mut self.links_percent, 0.0..=100.0))
                .on_hover_text("The strongest links are kept");
            self.unlinked_choice(ui);
            ui.checkbox(&mut self.show_legend, "Legend");
        });
    }

    /// What's open, what's going on, and what went wrong.
    pub(super) fn status_bar(&mut self, ui: &mut egui::Ui) {
        // On a line of its own, since it can be long.
        let mut read = false;
        if let Some(e) = &self.error {
            ui.horizontal_wrapped(|ui| {
                ui.colored_label(ui.visuals().error_fg_color, e);
                read = ui.small_button("OK").clicked();
            });
        }
        if read {
            self.error = None;
        }
        let mut show_problems = false;
        ui.horizontal_wrapped(|ui| {
            if let Some(d) = &self.dataset {
                let count = |n: usize| with_commas(n as u64);
                let (nodes, links) = (count(d.node_count()), count(d.draw_links.len()));
                ui.weak(format!("{nodes} nodes, {links} links"));
                if d.missing_count() > 0 {
                    let hidden = count(d.missing_count());
                    ui.weak(format!("· {hidden} hidden, without {}", lacking(d)))
                        .on_hover_text("There's nothing to place them by. Arrange them another way to see them.");
                }
                if d.problems.count > 0 {
                    let text = format!("{} to check", count(d.problems.count));
                    let text = egui::RichText::new(text).color(ui.visuals().warn_fg_color);
                    let button = egui::Button::new(text).small();
                    show_problems = ui.add(button).on_hover_text("Shows what").clicked();
                }
            }
            self.moment_status(ui);
            self.graph_status(ui);
            if self.unsaved.found && self.saving.is_none() {
                ui.weak("·");
                ui.colored_label(ui.visuals().warn_fg_color, "Unsaved changes");
                let hint = "Saves everything in a project file: colours, filters, pins and the rest";
                if ui.small_button("Save").on_hover_text(hint).clicked() {
                    let ctx = ui.ctx().clone();
                    self.save(&ctx, false);
                }
            }
            let doing = match (&self.loading, &self.saving) {
                (Some(_), _) => Some("Opening"),
                (_, Some(_)) => Some("Saving"),
                _ => None,
            };
            if let Some(doing) = doing {
                ui.spinner();
                ui.label(doing);
            }
            if let Some(job) = &self.layout {
                show_layout(ui, job);
            }
            self.finding.show_progress(ui);
            if let Some(m) = &self.message {
                ui.weak(m);
            }
        });
        if show_problems {
            self.show_tab(Tab::Network);
        }
    }
}

/// How far a layout is, and a way to stop it.
fn show_layout(ui: &mut egui::Ui, job: &LayoutJob) {
    let bar = egui::ProgressBar::new(job.progress()).text("Laying out");
    ui.add(bar.desired_width(180.0));
    if ui.small_button("Stop").clicked() {
        job.stop();
    }
}

/// What nodes that can't be placed are without.
fn lacking(d: &Dataset) -> String {
    if d.arrangement != Arrangement::Axes {
        return "coordinates".into();
    }
    let layers = d.layering.as_ref().map(|l| l.columns[0]);
    if d.along
        .iter()
        .any(|a| matches!(a, Along::Column { column, .. } if Some(*column) == layers))
    {
        return "links, so in no layer".into();
    }
    let columns = d.along.iter().filter_map(|along| match along {
        Along::Column { column, .. } => Some(d.network.columns[*column].name.as_str()),
        _ => None,
    });
    format!("a value for {}", columns.collect::<Vec<_>>().join(" or "))
}
