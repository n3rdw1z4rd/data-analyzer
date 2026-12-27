//! Comparing two versions: lists of what's different, and colors for it.

use da_analysis::communities::Search;
use da_analysis::filter::ColorBy;
use da_core::compare::Fate;
use eframe::egui;

use super::analyses::Listed;
use super::finding::{Kind, Task, What};
use super::words::with_commas;
use super::{App, panel};
use crate::color::{Coloring, swatch};
use crate::comparison::Regrouped;

/// Most lines in one list.
const MAX_LISTED: usize = 500;

/// The lists of differences.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum List {
    #[default]
    Appeared,
    Gone,
    Updated,
    Linked,
    Unlinked,
    Moved,
}

impl App {
    /// Compare with another version, or stop comparing.
    pub(super) fn compare_with(&mut self, base: Option<usize>) {
        let Some(d) = &mut self.dataset else { return };
        let was = d.compared().map(|c| c.base);
        if was == base {
            return;
        }
        // It would add to the network as it is now.
        self.finding.stop();
        d.compare_with(base);
        if was.is_none() {
            let color = &mut self.boxes.first_look().color;
            self.color_before = Some(std::mem::replace(color, ColorBy::Change));
        } else if base.is_none() {
            let before = self.color_before.take();
            let color = &mut self.boxes.first_look().color;
            if *color == ColorBy::Change {
                *color = before.unwrap_or(ColorBy::Nothing);
            }
        }
        if was.is_none() {
            self.analyses.listed = Some(Listed::Differences);
        }
        self.version_changed();
    }

    /// Which versions are compared, and what's different.
    pub(super) fn compare_section(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let Some(v) = self.dataset.as_ref().and_then(|d| d.versions.as_ref()) else {
            return;
        };
        let Some(c) = &v.compared else {
            ui.weak("Check Compare with to see what's different between two versions.");
            return;
        };
        let (from, to) = (c.base.min(v.now), c.base.max(v.now));
        ui.label(format!("From {}", v.name_of(from)));
        ui.label(format!("to {}", v.name_of(to)));
        if from == to {
            ui.weak("That's the same version. Go to another, or choose another to compare with.");
            return;
        }
        if c.is_same() {
            ui.label("Nothing is different.");
        }
        let moved = c.regrouped.as_ref().map(|r| r.moves.moved.len());
        let mut lists = vec![
            (List::Appeared, "Appeared", c.appeared.len()),
            (List::Gone, "Gone", c.gone.len()),
            (List::Updated, "Updated", c.updated.len()),
            (List::Linked, "New links", c.linked.len()),
            (List::Unlinked, "Links gone", c.unlinked.len()),
        ];
        lists.extend(moved.map(|count| (List::Moved, "Changed group", count)));
        ui.horizontal_wrapped(|ui| {
            for (list, title, count) in lists {
                let text = format!("{title} {}", with_commas(count as u64));
                ui.selectable_value(&mut self.compare_list, list, text);
            }
        });
        // The list of moves goes when another version is chosen.
        let list = match self.compare_list {
            List::Moved if moved.is_none() => List::Appeared,
            list => list,
        };
        ui.weak(match list {
            List::Appeared => "Nodes that only the later version has.",
            List::Gone => "Nodes that only the earlier version has.",
            List::Updated => "Nodes in both, with other details.",
            List::Linked => "Between nodes that are in both versions.",
            List::Unlinked => "Between nodes that are in both versions.",
            List::Moved => {
                "Nodes that went to another community. Each is named after its best connected node."
            }
        });
        if list == List::Linked && c.diff.links_changed > 0 {
            let count = with_commas(c.diff.links_changed as u64);
            ui.weak(format!("Links with another strength: {count}."));
        }

        // What to show on each line, and where a click goes.
        let names = &c.diff.later.names;
        let name = |n: u32| names[n as usize].as_str();
        let nodes = |nodes: &[u32]| -> (Vec<(String, u32)>, usize) {
            let lines = nodes.iter().take(MAX_LISTED);
            (lines.map(|&n| (name(n).into(), n)).collect(), nodes.len())
        };
        let links = |links: &[[u32; 2]]| -> (Vec<(String, u32)>, usize) {
            let line = |&[a, b]: &[u32; 2]| (format!("{} → {}", name(a), name(b)), a);
            let lines = links.iter().take(MAX_LISTED);
            (lines.map(line).collect(), links.len())
        };
        let (lines, count) = match list {
            List::Appeared => nodes(&c.appeared),
            List::Gone => nodes(&c.gone),
            List::Linked => links(&c.linked),
            List::Unlinked => links(&c.unlinked),
            List::Updated => {
                let line = |&n: &u32| {
                    let what = c.diff.differences(n);
                    let what: Vec<String> = what.iter().map(|w| c.describe(w)).collect();
                    (format!("{}  {}", name(n), what.join(", ")), n)
                };
                let lines = c.updated.iter().take(MAX_LISTED).map(line);
                (lines.collect(), c.updated.len())
            }
            List::Moved => match &c.regrouped {
                None => (Vec::new(), 0),
                Some(r) => {
                    let line = |m: &da_analysis::moves::Move| {
                        let way = r.describe(m.from, m.to);
                        (format!("{}  {way}", name(m.node)), m.node)
                    };
                    let moved = &r.moves.moved;
                    let lines = moved.iter().take(MAX_LISTED).map(line);
                    (lines.collect(), moved.len())
                }
            },
        };
        let mut go_to = None;
        if lines.is_empty() {
            ui.label("None.");
        } else {
            panel::tall_list(ui, "differences", |ui| {
                for (title, node) in &lines {
                    let is_selected = self.is_chosen(*node);
                    if ui
                        .selectable_label(is_selected, panel::line(title, self.stands_out(*node)))
                        .clicked()
                    {
                        go_to = Some(*node);
                    }
                }
                if count > lines.len() {
                    let more = with_commas((count - lines.len()) as u64);
                    ui.weak(format!("and {more} more"));
                }
            });
        }
        self.moves_found(ui);
        if !self.finding.progress(ui, Kind::Moves) {
            let button = egui::Button::new("Compare communities");
            let hint = "Finds the communities of both versions, and who went to another. \
                        Uses the detail chosen under Communities.";
            let button = ui.add_enabled(self.can_find(), button);
            if button.on_hover_text(hint).clicked() {
                self.find_moves(&ctx);
            }
        }
        if let Some(node) = go_to {
            self.go_to(node);
        }
    }

    /// How far the moves can be trusted.
    fn moves_found(&self, ui: &mut egui::Ui) {
        let compared = self.dataset.as_ref().and_then(|d| d.compared());
        let Some(r) = compared.and_then(|c| c.regrouped.as_ref()) else {
            return;
        };
        ui.weak(format!(
            "{} of the {} nodes in a community both times went to another.",
            with_commas(r.moves.moved.len() as u64),
            with_commas(r.moves.shared as u64)
        ));
        if r.moves.unsure > 0 {
            let count = with_commas(r.moves.unsure as u64);
            ui.weak(format!(
                "Another {count} may have, but the search isn't certain where they belong."
            ));
        }
        if r.is_weak {
            let text = "One of the versions hardly has communities, so this means little.";
            ui.colored_label(ui.visuals().warn_fg_color, text);
        }
    }

    /// Start looking for communities in both versions.
    fn find_moves(&mut self, ctx: &egui::Context) {
        let Some(c) = self.dataset.as_ref().and_then(|d| d.compared()) else {
            return;
        };
        let diff = c.diff.clone();
        let search = Search {
            detail: self.communities_detail,
            ..Search::default()
        };
        self.find(
            ctx,
            Task {
                kind: Kind::Moves,
                steps: search.steps() * 2,
                within: None,
                by_itself: false,
            },
            move |_, step| Regrouped::find(&diff, search, step),
            |_, regrouped| What::Moves(regrouped),
        );
    }

    /// What's different about the selected node.
    pub(super) fn node_change(&self, ui: &mut egui::Ui, node: u32) {
        let Some(d) = &self.dataset else { return };
        let Some(c) = d.compared() else { return };
        let colors = Coloring::by_change(c);
        let mut line = |text: String| {
            ui.horizontal_top(|ui| {
                swatch(ui, colors.of(node));
                ui.add(egui::Label::new(text).wrap());
            });
        };
        if let Some(what) = colors.name_of(node) {
            line(format!("Compared: {what}."));
        }
        // Of a node that came or went, every detail would be different.
        if c.diff.fates[node as usize] == Fate::Updated {
            for what in c.diff.differences(node) {
                ui.add(egui::Label::new(c.describe(&what)).wrap());
            }
        }
        if let Some(way) = c.regrouped.as_ref().and_then(|r| r.about(node)) {
            ui.add(egui::Label::new(format!("Community: {way}")).wrap());
        }
    }
}
