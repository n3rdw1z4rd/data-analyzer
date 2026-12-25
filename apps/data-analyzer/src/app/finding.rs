//! Analyses that run in the background and add what they find to the network as
//! columns. One at a time, so that none loses what another added.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use da_analysis::alike::{self, Field};
use da_core::{Network, Summary};
use eframe::egui;

use super::App;
use super::boxes::Pick;
use super::matching::Matching;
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
    Communities,
    KeyNodes,
    Layers,
    Odd,
    Moves,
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
    kind: Kind,
    /// Gives `None` if it was stopped.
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
        let is_this = self.running.as_ref().is_some_and(|r| r.kind == kind);
        if is_this {
            self.show_progress(ui);
        }
        is_this
    }

    /// Draw how far it is, whichever it is.
    pub fn show_progress(&mut self, ui: &mut egui::Ui) {
        let Some(running) = &self.running else { return };
        let done = running.done.load(Ordering::Relaxed) as f32 / running.steps as f32;
        let mut stop = false;
        ui.horizontal(|ui| {
            let text = match running.kind {
                Kind::Communities => "Finding communities",
                Kind::KeyNodes => "Finding key nodes",
                Kind::Layers => "Finding layers",
                Kind::Odd => "Finding odd ones",
                Kind::Moves => "Comparing",
            };
            ui.add(egui::ProgressBar::new(done).text(text).desired_width(180.0));
            stop = ui.button("Stop").clicked();
        });
        if stop {
            self.stop();
        }
    }
}

impl App {
    /// Whether an analysis can start. While a rule is worked out it can't: the
    /// rule would bring back the network without the new columns.
    pub(super) fn can_find(&self) -> bool {
        !self.busy() && !self.rule.is_busy() && !self.finding.is_busy()
    }

    /// Start an analysis. `search` does the work, calling what it's given after
    /// each of its `steps`; `add` puts the answer in the network.
    pub(super) fn find<T: Send>(
        &mut self,
        ctx: &egui::Context,
        kind: Kind,
        steps: u32,
        search: impl FnOnce(&Network, &(dyn Fn() -> bool + Sync)) -> Option<T> + Send + 'static,
        add: impl FnOnce(&mut Network, T) -> What + Send + 'static,
    ) {
        let Some(d) = &self.dataset else { return };
        let before = d.network.clone();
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
                let Some(answer) = on_spare_cores(|| search(&before, &step)) else {
                    return Ok(None);
                };
                let mut network = (*before).clone();
                let what = add(&mut network, answer);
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
            kind,
            job,
            done,
            steps,
            stop,
        });
    }

    /// Take in what was found once it's there.
    pub(super) fn receive_finding(&mut self, ctx: &egui::Context) {
        let Some(result) = self.finding.running.as_ref().and_then(|r| r.job.poll()) else {
            return;
        };
        self.finding.running = None;
        match result {
            Ok(Some(found)) => self.show_found(ctx, found),
            Ok(None) => {}
            Err(e) => self.error = Some(e),
        }
    }

    /// Show the network with its new columns.
    fn show_found(&mut self, ctx: &egui::Context, found: Found) {
        let (Some(d), Some(table)) = (&mut self.dataset, &mut self.table) else {
            return;
        };
        if !Arc::ptr_eq(&d.network, &found.before) {
            return;
        }
        d.network = Arc::new(found.network);
        d.summaries = found.summaries;
        d.fields = found.fields;
        // Show it at once: communities by colour, key nodes and layers by size.
        let columns = match found.what {
            What::Groups(groups) => {
                let columns = vec![groups.column, groups.certainty];
                // The one shown isn't among these.
                let column = &d.network.columns[groups.column].name;
                self.boxes
                    .unpick(&Pick::Community(column.clone(), String::new()));
                self.colouring = d.colouring(Some(groups.column));
                // What stood out from the old ones may not from these.
                if let Some(odd) = d.oddities.as_mut().filter(|o| o.by == groups.column) {
                    odd.outdated = true;
                }
                d.groups = Some(groups);
                columns
            }
            What::Keys(keys) => {
                let columns = keys.columns.to_vec();
                d.size_by = Some(keys.column(Measure::Paths));
                d.keys = Some(keys);
                columns
            }
            What::Layers(layering) => {
                let columns = layering.columns.to_vec();
                // Circles may be others now.
                self.boxes.unpick(&Pick::Circle(Vec::new()));
                // In one big circle everyone is needed by nearly everyone, so all nodes
                // would be huge.
                if !layering.is_mostly_circular() {
                    d.size_by = Some(layering.columns[2]);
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
                self.colouring = d.colouring_by_change();
                Vec::new()
            }
        };
        d.resize();
        table.update(&d.network);

        // There may be more to match on now. What's ticked stays ticked.
        let mut ticked = BTreeMap::new();
        self.matching.save(|name, value| {
            ticked.insert(name.to_string(), value);
        });
        self.matching = Matching::new(d);
        self.matching.restore(&ticked);

        // An axis may use a column that was just replaced.
        let along = d.along;
        let is_new =
            |a: &Along| matches!(a, Along::Column { column, .. } if columns.contains(column));
        let moves = d.arrangement == Arrangement::Axes && along.iter().any(is_new);
        // An answer from a rule was made for the network without these columns.
        self.forget_rule();
        if moves {
            self.arrange_on_axes(ctx, along);
        }
        self.recolour();
        self.scan();
    }
}
