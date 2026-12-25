//! Finding communities, and the list of what was found.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use da_analysis::alike::{self, Field};
use da_analysis::communities::Search;
use da_core::{Network, Summary};
use eframe::egui;

use super::App;
use super::matching::Matching;
use super::rule::with_commas;
use crate::colour::{Colouring, swatch};
use crate::dataset::{Along, Arrangement};
use crate::groups::Groups;
use crate::jobs::{Job, on_spare_cores};

/// Most communities listed in the panel.
const MAX_LISTED: usize = 200;

/// A network with its communities filled in, and what depends on its columns.
struct Found {
    /// The network it was worked out for, to notice if it's another by now.
    before: Arc<Network>,
    network: Network,
    summaries: Vec<Summary>,
    fields: Vec<Field>,
    groups: Groups,
}

/// A search going on in the background.
struct Running {
    job: Job<Option<Found>>,
    done: Arc<AtomicU32>,
    steps: u32,
    stop: Arc<AtomicBool>,
}

impl Drop for Running {
    /// Nobody is waiting any more, so don't keep the processor busy.
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// How to look for communities next, and any search going on.
pub(super) struct Finding {
    detail: f64,
    running: Option<Running>,
}

impl Default for Finding {
    fn default() -> Self {
        Self {
            detail: Search::default().detail,
            running: None,
        }
    }
}

impl Finding {
    /// Start with the settings the present communities were found with.
    pub fn new(groups: Option<&Groups>) -> Self {
        let mut finding = Self::default();
        if let Some(groups) = groups {
            finding.detail = groups.search.detail;
        }
        finding
    }

    /// Give up on a search going on.
    pub fn stop(&mut self) {
        self.running = None;
    }
}

impl App {
    /// Start looking for communities in the background.
    fn find_communities(&mut self, ctx: &egui::Context) {
        let Some(d) = &self.dataset else { return };
        let (before, old) = (d.network.clone(), d.groups.clone());
        let search = Search {
            detail: self.finding.detail,
            ..Search::default()
        };
        let (done, stop) = (
            Arc::new(AtomicU32::new(0)),
            Arc::new(AtomicBool::new(false)),
        );
        let job = Job::start(ctx, {
            let (done, stop, ctx) = (done.clone(), stop.clone(), ctx.clone());
            move || {
                let step = || {
                    done.fetch_add(1, Ordering::Relaxed);
                    ctx.request_repaint();
                    !stop.load(Ordering::Relaxed)
                };
                let Some(found) = on_spare_cores(|| search.run(&before, step)) else {
                    return Ok(None);
                };
                let mut network = (*before).clone();
                let groups = Groups::add(&mut network, old.as_ref(), &found, search);
                let columns = network.columns.iter();
                let summaries: Vec<Summary> = columns.map(|c| c.values.summary()).collect();
                Ok(Some(Found {
                    fields: alike::fields(&network, &summaries),
                    before,
                    network,
                    summaries,
                    groups,
                }))
            }
        });
        self.finding.running = Some(Running {
            job,
            done,
            steps: search.steps(),
            stop,
        });
    }

    /// Take in communities once they're found.
    pub(super) fn receive_communities(&mut self, ctx: &egui::Context) {
        let Some(result) = self.finding.running.as_ref().and_then(|r| r.job.poll()) else {
            return;
        };
        self.finding.running = None;
        match result {
            Ok(Some(found)) => self.show_communities(ctx, found),
            Ok(None) => {}
            Err(e) => self.error = Some(e),
        }
    }

    /// Show the communities, in colour.
    fn show_communities(&mut self, ctx: &egui::Context, found: Found) {
        let (Some(d), Some(table)) = (&mut self.dataset, &mut self.table) else {
            return;
        };
        if !Arc::ptr_eq(&d.network, &found.before) {
            return;
        }
        let column = found.groups.column;
        d.network = Arc::new(found.network);
        d.summaries = found.summaries;
        d.fields = found.fields;
        d.groups = Some(found.groups);
        table.only = None;
        table.update(&d.network);
        self.colouring = Colouring::new(&d.network, Some(column));

        // There's more to match on now. What's ticked stays ticked.
        let mut ticked = BTreeMap::new();
        self.matching.save(|name, value| {
            ticked.insert(name.to_string(), value);
        });
        self.matching = Matching::new(d);
        self.matching.restore(&ticked);
        let is_it = |a: &Along| matches!(a, Along::Column { column: c, .. } if *c == column);
        let along = d.along;
        let moves = d.arrangement == Arrangement::Axes && along.iter().any(is_it);
        // Its links were made for the network without these columns.
        self.forget_rule();
        if moves {
            self.arrange_on_axes(ctx, along);
        }
        self.recolour();
        self.scan();
    }

    /// Controls to find communities, and what was found.
    pub(super) fn communities_section(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let Some(d) = &self.dataset else { return };
        if d.draw_links.is_empty() {
            ui.weak("Communities come from links, and there are none yet.");
            return;
        }
        ui.add_enabled_ui(!self.busy() && self.finding.running.is_none(), |ui| {
            let detail = egui::Slider::new(&mut self.finding.detail, 0.1..=10.0)
                .logarithmic(true)
                .max_decimals(2)
                .text("detail");
            ui.add(detail)
                .on_hover_text("Higher finds more, smaller communities");
        });
        match &self.finding.running {
            Some(running) => {
                let done = running.done.load(Ordering::Relaxed) as f32 / running.steps as f32;
                let mut stop = false;
                ui.horizontal(|ui| {
                    let bar = egui::ProgressBar::new(done).text("Finding communities");
                    ui.add(bar.desired_width(180.0));
                    stop = ui.button("Stop").clicked();
                });
                if stop {
                    self.finding.stop();
                }
            }
            None => {
                let button = egui::Button::new("Find communities");
                let hint = "Groups of nodes with more links between them than chance would give";
                // A rule being worked out would come with the old columns.
                let can_start = !self.busy() && !self.rule.is_busy();
                if ui
                    .add_enabled(can_start, button)
                    .on_hover_text(hint)
                    .clicked()
                {
                    self.find_communities(&ctx);
                }
            }
        }
        self.communities_found(ui);
    }

    /// What was found: how good it is, and a list to pick from.
    fn communities_found(&mut self, ui: &mut egui::Ui) {
        let (Some(d), Some(table)) = (&self.dataset, &mut self.table) else {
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
        let mut chosen = table.only.as_ref().map(|(_, value)| value.clone());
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
            table.only = chosen.map(|value| (groups.column, value));
            table.update(&d.network);
            self.recolour();
        }
    }
}
