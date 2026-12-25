//! Finding communities, and the list of what was found.

use da_analysis::communities::Search;
use eframe::egui;

use super::App;
use super::finding::{Kind, What};
use super::rule::with_commas;
use crate::colour::swatch;
use crate::groups::Groups;
use crate::table::Only;

/// Most communities listed in the panel.
const MAX_LISTED: usize = 200;

impl App {
    /// Start looking for communities in the background.
    fn find_communities(&mut self, ctx: &egui::Context) {
        let old = self.dataset.as_ref().and_then(|d| d.groups.clone());
        let search = Search {
            detail: self.communities_detail,
            ..Search::default()
        };
        self.find(
            ctx,
            Kind::Communities,
            search.steps(),
            move |network, step| search.run(network, step),
            move |network, found| What::Groups(Groups::add(network, old.as_ref(), &found, search)),
        );
    }

    /// Controls to find communities, and what was found.
    pub(super) fn communities_section(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let Some(d) = &self.dataset else { return };
        if d.draw_links.is_empty() {
            ui.weak("Communities come from links, and there are none yet.");
            return;
        }
        ui.add_enabled_ui(self.can_find(), |ui| {
            let detail = egui::Slider::new(&mut self.communities_detail, 0.1..=10.0)
                .logarithmic(true)
                .max_decimals(2)
                .text("detail");
            ui.add(detail)
                .on_hover_text("Higher finds more, smaller communities");
        });
        if !self.finding.progress(ui, Kind::Communities) {
            let button = egui::Button::new("Find communities");
            let hint = "Groups of nodes with more links between them than chance would give";
            let button = ui.add_enabled(self.can_find(), button);
            if button.on_hover_text(hint).clicked() {
                self.find_communities(&ctx);
            }
        }
        self.communities_found(ui);
    }

    /// What was found: how good it is, and a list to pick from.
    fn communities_found(&mut self, ui: &mut egui::Ui) {
        let (Some(d), Some(table)) = (&self.dataset, &self.table) else {
            return;
        };
        let Some(groups) = &d.groups else { return };
        let warning = ui.visuals().warn_fg_color;
        if groups.outdated {
            ui.colored_label(warning, "The links have changed since. Find them again.");
        }
        let count = with_commas(groups.list.len() as u64);
        let about = format!(
            "{count} found. Score {:.2}, against {:.2} if links were shuffled.",
            groups.score, groups.shuffled
        );
        let s = groups.search;
        let how = format!(
            "The score is modularity: how much more is linked inside communities than \
             chance would give, up to 1.\n\nFound with the Leiden method at detail {}, as the \
             best of {} starts, and compared with {} shuffles. Seed {}.",
            s.detail, s.starts, s.shuffles, s.seed
        );
        ui.weak(about).on_hover_text(how);
        if groups.is_chance() {
            let text = "That's hardly better than chance, so don't read much into them.";
            ui.colored_label(warning, text);
        }
        let mut chosen = match &table.only {
            Some(Only::Value(_, value)) => Some(value.clone()),
            _ => None,
        };
        let before = chosen.clone();
        egui::ScrollArea::vertical()
            .id_salt("communities")
            .max_height(220.0)
            .show(ui, |ui| {
                for group in groups.list.iter().take(MAX_LISTED) {
                    let is_chosen = chosen.as_ref() == Some(&group.name);
                    ui.horizontal(|ui| {
                        if self.colouring.column == Some(groups.column) {
                            let place = self.colouring.groups.iter().position(|g| *g == group.name);
                            swatch(ui, self.colouring.of_group(place.unwrap_or(usize::MAX)));
                        }
                        let size = with_commas(group.size as u64);
                        let sure = (group.certainty * 100.0).floor();
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            // Room for the scroll bar.
                            ui.add_space(12.0);
                            ui.weak(format!("{size:>6} {sure:>4}%")).on_hover_text(
                                "How many nodes it has, and how much of it comes back when \
                                 the search is repeated",
                            );
                            ui.with_layout(
                                egui::Layout::left_to_right(egui::Align::Center),
                                |ui| {
                                    let name = egui::Button::selectable(is_chosen, &group.name);
                                    if ui.add(name.truncate()).clicked() {
                                        chosen = (!is_chosen).then(|| group.name.clone());
                                    }
                                },
                            );
                        });
                    });
                    if let Some(shared) = &group.shared {
                        ui.add(
                            egui::Label::new(egui::RichText::new(format!("  {shared}")).weak())
                                .truncate(),
                        );
                    }
                }
                if groups.list.len() > MAX_LISTED {
                    let more = with_commas((groups.list.len() - MAX_LISTED) as u64);
                    ui.weak(format!("and {more} smaller ones, in the table"));
                }
            });
        if chosen != before {
            let column = groups.column;
            self.show_only(chosen.map(|value| Only::Value(column, value)));
        }
    }
}
