//! Finding communities, and the list of what was found.

use std::collections::HashSet;

use da_analysis::communities::Search;
use da_analysis::filter::Analysis;
use da_core::Values;
use eframe::egui;

use super::analyses::Nodes;
use super::finding::{Kind, Task, What};
use super::tools::Pick;
use super::words::with_commas;
use super::{App, panel};
use crate::color::{FADED, swatch};
use crate::groups::Groups;

/// Most communities listed in the panel.
const MAX_LISTED: usize = 200;

impl App {
    /// Start looking for communities among some nodes.
    pub(super) fn find_communities(&mut self, ctx: &egui::Context, within: Nodes, by_itself: bool) {
        let old = self.dataset.as_ref().and_then(|d| d.groups.clone());
        let search = Search {
            detail: self.communities_detail,
            ..Search::default()
        };
        let task = Task {
            kind: Kind::Analysis(Analysis::Communities),
            steps: search.steps(),
            within,
            by_itself,
        };
        self.find(
            ctx,
            task,
            move |network, step| search.run(network, step),
            move |network, found| What::Groups(Groups::add(network, old.as_ref(), &found, search)),
        );
    }

    /// What was found: how good it is, and a list to pick from.
    pub(super) fn communities_found(&mut self, ui: &mut egui::Ui) {
        let Some(d) = &self.dataset else { return };
        let Some(groups) = &d.groups else { return };
        let warning = ui.visuals().warn_fg_color;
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
        let column = &d.network.columns[groups.column].name;
        let pick = |name: &str| Pick::Community(column.clone(), name.into());
        let mut clicked = None;
        // Those that a filter leaves something of. All of them without a filter.
        let is_filtering = self.table.as_ref().is_some_and(|t| t.is_searching());
        let left: Option<HashSet<&str>> = match &d.network.columns[groups.column].values {
            Values::Text(names) if is_filtering => {
                let nodes = (0u32..)
                    .zip(names.iter())
                    .filter(|(n, _)| self.stands_out(*n));
                Some(nodes.map(|(_, name)| name).collect())
            }
            _ => None,
        };
        panel::tall_list(ui, "communities", |ui| {
            for group in groups.list.iter().take(MAX_LISTED) {
                let is_chosen = self.tools.is_picked(&pick(&group.name));
                let is_left = left.as_ref().is_none_or(|l| l.contains(&*group.name));
                ui.horizontal(|ui| {
                    if let Some(coloring) = self.paint.by_column(groups.column) {
                        let place = coloring.groups.iter().position(|g| *g == group.name);
                        let color = coloring.of_group(place.unwrap_or(usize::MAX));
                        swatch(ui, if is_left { color } else { FADED });
                    }
                    let size = with_commas(group.size as u64);
                    let sure = (group.certainty * 100.0).floor();
                    ui.weak(format!("{size:>6} {sure:>4}%")).on_hover_text(
                        "How many nodes it has, and how much of it comes back when \
                             the search is repeated",
                    );
                    if ui
                        .selectable_label(is_chosen, panel::line(&group.name, is_left))
                        .clicked()
                    {
                        clicked = Some(pick(&group.name));
                    }
                });
                if let Some(shared) = &group.shared {
                    ui.weak(format!("  {shared}"));
                }
            }
            if groups.list.len() > MAX_LISTED {
                let more = with_commas((groups.list.len() - MAX_LISTED) as u64);
                ui.weak(format!("and {more} smaller ones, in the table"));
            }
        });
        if let Some(pick) = clicked {
            self.tools.pick(&pick);
        }
    }
}
