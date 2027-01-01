//! Analyses that run in the background and add what they find to the network as
//! columns. One at a time, so that none loses what another added.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::Instant;

use da_analysis::alike::{self, Field};
use da_analysis::filter::{Analysis, ColorBy, SizeBy};
use da_core::{Network, Summary};
use eframe::egui;

use super::App;
use super::analyses::Nodes;
use super::tools::Pick;
use crate::comparison::Regrouped;
use crate::dataset::{Along, Arrangement};
use crate::dependencies::Layering;
use crate::groups::Groups;
use crate::jobs::{Job, on_spare_cores};
use crate::key_nodes::{KeyNodes, Measure};
use crate::oddities::Oddities;

/// What an analysis found.
pub(super) enum What {
    Groups(Groups),
    Keys(KeyNodes),
    Layers(Layering),
    Odd(Oddities),
    Moves(Regrouped),
}

/// Which analysis it is.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    /// One with a tool in the node graph.
    Analysis(Analysis),
    /// Who moved to another community between two versions.
    Moves,
}

/// What to do, besides the work itself.
pub(super) struct Task {
    pub kind: Kind,
    /// How many times it says that it's got further.
    pub steps: u32,
    /// The nodes to look at. Links to others don't count.
    pub within: Nodes,
    /// Nobody asked for it, so it shouldn't change how things look.
    pub by_itself: bool,
}

/// A network with the new columns filled in, and what depends on its columns.
struct Found {
    /// The network it was worked out for, to notice if it's another by now.
    before: Arc<Network>,
    network: Network,
    summaries: Vec<Summary>,
    fields: Vec<Field>,
    what: What,
}

/// An analysis going on in the background.
struct Running {
    task: Task,
    started: Instant,
    /// Gives `None` if it was stopped.
    job: Job<Option<Found>>,
    done: Arc<AtomicU32>,
    stop: Arc<AtomicBool>,
}

impl Running {
    /// How much of it is done, from 0 to 1.
    fn share(&self) -> f32 {
        self.done.load(Ordering::Relaxed) as f32 / self.task.steps.max(1) as f32
    }
}

impl Drop for Running {
    /// Nobody is waiting anymore, so don't keep the processor busy.
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// The analysis going on, if any.
#[derive(Default)]
pub(super) struct Finding {
    running: Option<Running>,
}

impl Finding {
    /// Give up on it.
    pub fn stop(&mut self) {
        self.running = None;
    }

    pub fn is_busy(&self) -> bool {
        self.running.is_some()
    }

    /// Draw how far it is, if it's of this kind. Returns whether it is.
    pub fn progress(&mut self, ui: &mut egui::Ui, kind: Kind) -> bool {
        let is_this = self.running.as_ref().is_some_and(|r| r.task.kind == kind);
        if is_this && self.show_progress(ui) {
            self.stop();
        }
        is_this
    }

    /// The analysis that's at work.
    pub fn analysis(&self) -> Option<Analysis> {
        match self.running.as_ref()?.task.kind {
            Kind::Analysis(analysis) => Some(analysis),
            Kind::Moves => None,
        }
    }

    /// How far an analysis is, from 0 to 1, if it's at work.
    pub fn progress_of(&self, analysis: Analysis) -> Option<f32> {
        let is_it = |r: &&Running| r.task.kind == Kind::Analysis(analysis);
        self.running.as_ref().filter(is_it).map(Running::share)
    }

    /// Draw how far it is, whichever it is. Returns whether to stop it.
    pub fn show_progress(&self, ui: &mut egui::Ui) -> bool {
        let Some(running) = &self.running else {
            return false;
        };
        let done = running.share();
        let mut stop = false;
        ui.horizontal(|ui| {
            let text = match running.task.kind {
                Kind::Analysis(Analysis::Communities) => "Finding communities",
                Kind::Analysis(Analysis::KeyNodes) => "Finding key nodes",
                Kind::Analysis(Analysis::Dependencies) => "Finding layers",
                Kind::Analysis(Analysis::Odd) => "Finding odd ones",
                Kind::Moves => "Comparing",
            };
            ui.add(egui::ProgressBar::new(done).text(text).desired_width(180.0));
            stop = ui.button("Stop").clicked();
        });
        stop
    }
}

impl App {
    /// Stop what's going on, and don't start it again by itself.
    pub(super) fn stop_analysis(&mut self) {
        if let Some(Kind::Analysis(analysis)) = self.finding.running.as_ref().map(|r| r.task.kind) {
            self.analyses.leave_alone(analysis);
        }
        self.analyses.wants_layers = false;
        if let Some(opening) = &mut self.graph_opening {
            opening.stop();
        }
        self.finding.stop();
    }

    /// Whether an analysis can start. While links are made it can't: they'd come with the
    /// network without the new columns.
    pub(super) fn can_find(&self) -> bool {
        !self.busy() && !self.linking.is_busy() && !self.needs_links() && !self.finding.is_busy()
    }

    /// Start an analysis. `search` does the work, calling what it's given after
    /// each of the task's `steps`; `add` puts the answer in the network.
    pub(super) fn find<T: Send>(
        &mut self,
        ctx: &egui::Context,
        task: Task,
        search: impl FnOnce(&Network, &(dyn Fn() -> bool + Sync)) -> Option<T> + Send + 'static,
        add: impl FnOnce(&mut Network, T) -> What + Send + 'static,
    ) {
        let Some(d) = &self.dataset else { return };
        let before = d.network.clone();
        let (done, stop) = (
            Arc::new(AtomicU32::new(0)),
            Arc::new(AtomicBool::new(false)),
        );
        let within = task.within.clone();
        let job = Job::start(ctx, {
            let (done, stop, ctx) = (done.clone(), stop.clone(), ctx.clone());
            move || {
                let step = || {
                    done.fetch_add(1, Ordering::Relaxed);
                    ctx.request_repaint();
                    !stop.load(Ordering::Relaxed)
                };
                let mut network = match &within {
                    None => (*before).clone(),
                    Some(nodes) => before.among(nodes),
                };
                let Some(answer) = on_spare_cores(|| search(&network, &step)) else {
                    return Ok(None);
                };
                let what = add(&mut network, answer);
                // The other links are still there. They just didn't count.
                if within.is_some() {
                    network.graph = before.graph.clone();
                    network.strength.clone_from(&before.strength);
                }
                let columns = network.columns.iter();
                let summaries: Vec<Summary> = columns.map(|c| c.values.summary()).collect();
                Ok(Some(Found {
                    fields: alike::fields(&network, &summaries),
                    before,
                    network,
                    summaries,
                    what,
                }))
            }
        });
        self.finding.running = Some(Running {
            task,
            started: Instant::now(),
            job,
            done,
            stop,
        });
    }

    /// Take in what was found once it's there.
    pub(super) fn receive_finding(&mut self, ctx: &egui::Context) {
        let Some(running) = &mut self.finding.running else {
            return;
        };
        let Some(result) = running.job.poll() else {
            return;
        };
        // Rust: `take` can't move parts out of something with a `Drop`, so swap this.
        let within = running.task.within.take();
        let (kind, by_itself) = (running.task.kind, running.task.by_itself);
        let time = running.started.elapsed();
        self.finding.running = None;
        match (result, kind) {
            (Ok(Some(found)), _) => {
                if let Kind::Analysis(analysis) = kind {
                    self.analyses.took(analysis, time);
                    self.analyses.made_for.insert(analysis, within);
                }
                self.show_found(ctx, found, by_itself);
            }
            (Ok(None), _) => {}
            (Err(e), kind) => {
                // It would only fail again.
                if let Kind::Analysis(analysis) = kind {
                    self.analyses.leave_alone(analysis);
                }
                self.error = Some(e);
            }
        }
    }

    /// Show the network with its new columns.
    fn show_found(&mut self, ctx: &egui::Context, found: Found, by_itself: bool) {
        let (Some(d), Some(table)) = (&mut self.dataset, &mut self.table) else {
            return;
        };
        if !Arc::ptr_eq(&d.network, &found.before) {
            return;
        }
        d.network = Arc::new(found.network);
        d.summaries = found.summaries;
        d.fields = found.fields;
        let is_layers = matches!(found.what, What::Layers(_));
        // Show it at once, if somebody asked: communities by color, key nodes and layers by size.
        let columns = match found.what {
            What::Groups(groups) => {
                let columns = vec![groups.column, groups.certainty];
                // The one shown isn't among these.
                let column = &d.network.columns[groups.column].name;
                self.tools
                    .unpick(&Pick::Community(column.clone(), String::new()));
                if !by_itself {
                    let new = ColorBy::Column(column.clone());
                    let color = &mut self.tools.first_look().color;
                    if *color != new {
                        self.removed.colors = Some(std::mem::replace(color, new));
                    }
                }
                // What stood out from the old ones may not from these.
                if let Some(odd) = d.oddities.as_mut().filter(|o| o.by == groups.column) {
                    odd.outdated = true;
                }
                d.groups = Some(groups);
                columns
            }
            What::Keys(keys) => {
                let columns = keys.columns.to_vec();
                if !by_itself {
                    let column = &d.network.columns[keys.column(Measure::Paths)];
                    let new = SizeBy::Column(column.name.clone());
                    let size = &mut self.tools.first_look().size;
                    if *size != new {
                        let old = std::mem::replace(size, new);
                        self.removed.sizes.insert(Analysis::KeyNodes, old);
                    }
                }
                d.keys = Some(keys);
                columns
            }
            What::Layers(layering) => {
                let columns = layering.columns.to_vec();
                // Circles may be others now.
                self.tools.unpick(&Pick::Circle(Vec::new()));
                // In one big circle everyone is needed by nearly everyone, so all nodes
                // would be huge.
                if !by_itself && !layering.is_mostly_circular() {
                    let column = &d.network.columns[layering.columns[2]];
                    let new = SizeBy::Column(column.name.clone());
                    let size = &mut self.tools.first_look().size;
                    if *size != new {
                        let old = std::mem::replace(size, new);
                        self.removed.sizes.insert(Analysis::Dependencies, old);
                    }
                }
                d.layering = Some(layering);
                columns
            }
            What::Odd(odd) => {
                let columns = odd.columns.to_vec();
                d.oddities = Some(odd);
                columns
            }
            What::Moves(moves) => {
                if let Some(c) = d.versions.as_mut().and_then(|v| v.compared.as_mut()) {
                    c.regrouped = Some(moves);
                }
                self.compare_list = super::compare::List::Moved;
                self.tools.first_look().color = ColorBy::Change;
                Vec::new()
            }
        };
        table.update(&d.network);

        self.match_again();
        let Some(d) = &self.dataset else { return };

        // An axis may use a column that was just replaced.
        let along = d.along;
        let is_new =
            |a: &Along| matches!(a, Along::Column { column, .. } if columns.contains(column));
        let moves = d.arrangement == Arrangement::Axes && along.iter().any(is_new);
        if moves {
            self.arrange_on_axes(ctx, along);
        }
        self.recolor();
        self.scan();
        if is_layers && std::mem::take(&mut self.analyses.wants_layers) {
            self.arrange_in_layers(ctx);
        }
    }
}
