//! What happens when tools are taken out of the node graph: what they did goes with them. Undo
//! brings back both.

use std::collections::{HashMap, HashSet};

use da_analysis::filter::{Analysis, ColorBy, Placed, SizeBy, Step};
use eframe::egui;

use super::App;
use super::tools::Tools;
use crate::color::{best_column, best_measure};
use crate::dataset::{Along, Arrangement, Dataset};
use crate::timeline::Timeline;

/// Which tools are there that do more than keep or drop nodes.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Present {
    /// Those that are on.
    pub used: Vec<Step>,
    /// Those that are switched off.
    pub off: Vec<Step>,
}

impl Present {
    pub fn new(tools: &Tools) -> Self {
        let counts = |step: &Step| step.is_settings() || step.makes_columns();
        let (filter, _) = tools.filter();
        let steps = filter.tools.into_iter().filter(|t| counts(&t.step));
        let (off, used): (Vec<_>, Vec<_>) = steps.partition(|t| t.off);
        let steps = |tools: Vec<Placed>| tools.into_iter().map(|t| t.step).collect();
        Self {
            used: steps(used),
            off: steps(off),
        }
    }

    /// Whether it's there, on or off.
    fn has(&self, step: &Step) -> bool {
        self.used.contains(step) || self.off.contains(step)
    }
}

/// What Undo needs to bring back what tools did.
#[derive(Default)]
pub(super) struct Removed {
    /// With the column it went by.
    pub timeline: Option<(String, Timeline)>,
    /// Analyses whose results went, and whether nodes were arranged by those.
    analyses: HashMap<Analysis, bool>,
    /// Analyses to do again, since their tools are back.
    pub again: HashSet<Analysis>,
    /// The colors and sizes that results took the place of.
    pub colors: Option<ColorBy>,
    pub sizes: HashMap<Analysis, SizeBy>,
}

/// How things were along the axes before columns went.
pub(super) struct Along3 {
    along: [Along; 3],
    written: [String; 3],
    arrangement: Arrangement,
    globe: Option<[String; 2]>,
}

impl Along3 {
    pub fn new(d: &Dataset) -> Self {
        Self {
            along: d.along,
            written: d.along.map(|a| d.write_along(a)),
            arrangement: d.arrangement,
            globe: d.globe_names(),
        }
    }
}

impl App {
    /// Undo what tools did that were just taken out.
    pub(super) fn follow_removals(&mut self, ctx: &egui::Context, before: &Present) {
        let now = Present::new(&self.tools);
        if now == *before {
            return;
        }
        let has_gone = |step: &Step| before.used.contains(step) && !now.used.contains(step);
        if has_gone(&Step::Timeline) {
            self.stop_timeline();
        }
        if has_gone(&Step::Layout)
            && let Some(looks) = self.looks()
        {
            self.apply_looks(ctx, &looks.without_layout(), false);
        }
        for analysis in Analysis::ALL {
            let step = Step::Analyze(analysis);
            // While it's only off, colors and sizes wait for it.
            if before.has(&step) && !now.has(&step) {
                self.change_looks_back(analysis, before.off.contains(&step));
            }
            // Whoever adds a tool anew also decides when it starts.
            if now.has(&step) && !before.has(&step) {
                self.removed.analyses.remove(&analysis);
            }
        }
    }

    /// Tools are back after Undo, so do again what they did.
    pub(super) fn follow_undo(&mut self) {
        let now = Present::new(&self.tools);
        for step in now.used {
            let Step::Analyze(analysis) = step else {
                continue;
            };
            if let Some(was_along) = self.removed.analyses.remove(&analysis) {
                self.removed.again.insert(analysis);
                self.analyses.wants_layers |= was_along && analysis == Analysis::Dependencies;
            }
        }
    }

    /// Show every moment at once, and the newest version.
    fn stop_timeline(&mut self) {
        if let (Some(t), Some(d)) = (self.timeline.take(), &self.dataset) {
            let name = d.network.columns[t.column].name.clone();
            self.removed.timeline = Some((name, t));
            self.recolor();
        }
        let versions = self.dataset.as_ref().and_then(|d| d.several_versions());
        if let Some((now, last)) = versions.map(|v| (v.now, v.count() - 1)) {
            self.compare_with(None);
            if now != last {
                self.choose_version(last);
            } else if let Some(v) = self.dataset.as_mut().and_then(|d| d.versions.as_mut()) {
                v.playing = false;
            }
        }
    }

    /// Color and size nodes as they were before an analysis did. If its tool `was_off`, what
    /// it found is gone already.
    fn change_looks_back(&mut self, analysis: Analysis, was_off: bool) {
        let Some(d) = &self.dataset else { return };
        let gone = d.found_columns(analysis);
        let there: HashSet<String> = d.network.columns.iter().map(|c| c.name.clone()).collect();
        let is_gone = |name: &String| gone.contains(name) || (was_off && !there.contains(name));
        let groups = best_column(&d.network, &d.summaries).filter(|&c| {
            let name = &d.network.columns[c].name;
            d.maker(name).is_none()
        });
        let usual = groups.or_else(|| best_measure(&d.network, d.coordinates));
        let usual = usual.map(|c| ColorBy::Column(d.network.columns[c].name.clone()));
        let color = self.removed.colors.clone();
        let color = color.or(usual).unwrap_or(ColorBy::Nothing);
        let size = self.removed.sizes.get(&analysis).cloned();
        let size = size.unwrap_or(SizeBy::Links);
        for look in self.tools.appearances() {
            if matches!(&look.color, ColorBy::Column(name) if is_gone(name)) {
                look.color = color.clone();
            }
            if matches!(&look.size, SizeBy::Column(name) if is_gone(name)) {
                look.size = size.clone();
            }
        }
    }

    /// Take out what analyses found whose tools are gone.
    pub(super) fn drop_findings(&mut self, ctx: &egui::Context) {
        if self.graph_opening.is_some() || self.bench.is_some() {
            return;
        }
        let has_tool = |a: Analysis| self.tools.uses(&Step::Analyze(a));
        if self.finding.analysis().is_some_and(|a| !has_tool(a)) {
            self.finding.stop();
        }
        let Some(d) = &self.dataset else { return };
        let is_over = |&a: &Analysis| d.is_outdated(a).is_some() && !has_tool(a);
        let mut over: Vec<Analysis> = Analysis::ALL.into_iter().filter(is_over).collect();
        // Something that's still being worked out would bring back the old columns.
        if over.is_empty() || !self.can_find() {
            return;
        }
        // Odd ones are about groups. Without those, there's nothing to say about them.
        let by = d.oddities.as_ref().map(|o| &d.network.columns[o.by].name);
        let by = by.and_then(|name| d.maker(name));
        if by.is_some_and(|a| over.contains(&a)) && !over.contains(&Analysis::Odd) {
            over.push(Analysis::Odd);
        }
        let Some(d) = &mut self.dataset else { return };
        let before = Along3::new(d);
        let mut gone = Vec::new();
        for &analysis in &over {
            let columns = d.found_columns(analysis);
            let is_it = |a: &Along| {
                matches!(a, Along::Column { column, .. }
                    if columns.contains(&d.network.columns[*column].name))
            };
            let was_along = d.arrangement == Arrangement::Axes && d.along.iter().any(is_it);
            self.removed.analyses.insert(analysis, was_along);
            self.analyses.made_for.remove(&analysis);
            gone.extend(columns);
        }
        for analysis in over {
            d.forget(analysis);
        }
        self.drop_columns(&gone);
        self.columns_replaced(ctx, &before);
    }

    /// Take out columns, and have everything that counts them know where the others are.
    pub(super) fn drop_columns(&mut self, gone: &[String]) {
        let Some(d) = &mut self.dataset else { return };
        let moved = d.drop_columns(gone);
        let to = |place: usize| moved.get(place).copied().flatten();
        self.odd_by = self.odd_by.and_then(to);
        self.timeline = self.timeline.take().and_then(|mut t| {
            t.column = to(t.column)?;
            Some(t)
        });
        if let Some(table) = &mut self.table {
            table.columns_moved(&moved);
        }
    }

    /// Show the columns that there are now. Nodes can't stay along one that's gone.
    pub(super) fn columns_replaced(&mut self, ctx: &egui::Context, before: &Along3) {
        let Some(d) = &mut self.dataset else { return };
        // Something like x can be from another tool now, or be back with a z.
        for (axis, written) in before.written.iter().enumerate() {
            if before.along[axis] != Along::Flat && d.along[axis] == Along::Flat {
                d.along[axis] = d.read_along(written);
            }
        }
        let is_flat = |all: [Along; 3]| all.map(|a| a == Along::Flat);
        let lost_axis =
            before.arrangement == Arrangement::Axes && is_flat(before.along) != is_flat(d.along);
        let other_globe = before.arrangement == Arrangement::Globe
            && d.arrangement == Arrangement::Globe
            && before.globe != d.globe_names();
        let has_globe = d.globe_columns().is_some();
        let now = d.along;
        if let Some(table) = &mut self.table {
            table.update(&d.network);
        }
        self.match_again();
        if lost_axis && now != [Along::Flat; 3] {
            self.arrange_on_axes(ctx, now);
        } else if other_globe && has_globe {
            self.arrange_on_globe();
        } else if lost_axis || other_globe {
            self.scatter();
        }
        self.recolor();
        self.scan();
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use da_analysis::communities::Search;
    use da_core::{Graph, Network};

    use super::*;
    use crate::groups::Groups;

    #[test]
    fn what_was_found_goes_without_a_trace() {
        let links = vec![[0, 1], [1, 2], [2, 0], [3, 4], [4, 5], [5, 3], [2, 3]];
        let names: Vec<String> = ["a", "b", "c", "d", "e", "f"].map(String::from).into();
        let graph = Graph::new(6, links).unwrap();
        let mut network = Network::new(graph, names, vec![1.0; 7], Vec::new()).unwrap();
        let search = Search::default();
        let found = search.run(&network, || true).unwrap();
        let groups = Groups::add(&mut network, None, &found, search);
        let mut d = Dataset::new("test".into(), network, vec![[0.0; 4]; 6]);
        d.groups = Some(groups);
        let columns = d.found_columns(Analysis::Communities);
        assert_eq!(columns.len(), 2);
        assert!(d.found_columns(Analysis::Odd).is_empty());

        d.forget(Analysis::Communities);
        d.drop_columns(&columns);
        assert!(d.network.columns.is_empty() && d.summaries.is_empty());
        assert_eq!(d.is_outdated(Analysis::Communities), None);
        assert_eq!(Arc::strong_count(&d.network), 1);
    }

    #[test]
    fn notices_which_tools_are_gone() {
        let mut tools = Tools::default();
        let before = Present::new(&tools);
        assert!(before.used == [Step::Layout] && before.off.is_empty());
        tools.add_analysis(Analysis::KeyNodes);
        tools.add_timeline();
        let now = Present::new(&tools);
        assert!(now.used.contains(&Step::Timeline));
        assert!(now.used.contains(&Step::Analyze(Analysis::KeyNodes)));
    }
}
