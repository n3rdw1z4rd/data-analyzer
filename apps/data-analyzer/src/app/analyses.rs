//! Tools as boxes in the node graph: what each looks for among the nodes wired into it,
//! what it found, and when it has to look again.

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use da_analysis::filter::Analysis;
use da_core::{Kind as Holds, Values};
use eframe::egui;
use egui_snarl::NodeId;

use super::App;
use super::boxes::Pick;
use super::details;
use super::looks::{Controls, Wish};
use super::rule::with_commas;
use crate::dataset::Dataset;
use crate::key_nodes::Measure;

/// An analysis that took no longer than this is done again by itself when needed.
const QUICK: Duration = Duration::from_millis(400);
/// How many results a box shows. The rest are in the list beside the graph.
const MOST_IN_BOX: usize = 3;
/// Longest name in a box.
const LONGEST: usize = 28;

/// The nodes that an analysis works on. `None` for all of them.
pub(super) type Nodes = Option<Vec<bool>>;

/// What's known about the tools, besides what they found.
#[derive(Default)]
pub(super) struct Analyses {
    /// The nodes wired into each tool's box, for boxes that are there and can work.
    pub wired: HashMap<Analysis, Nodes>,
    /// The nodes that each looked at last.
    pub made_for: HashMap<Analysis, Nodes>,
    /// Those that took no time to speak of.
    quick: HashSet<Analysis>,
    /// Do this one as soon as its box is ready.
    next: Option<Analysis>,
    /// Arrange nodes in layers once those are found.
    pub wants_layers: bool,
    /// The one whose list shows beside the graph.
    pub listed: Option<Listed>,
}

impl Analyses {
    /// Take note of how long one took.
    pub fn took(&mut self, analysis: Analysis, time: Duration) {
        if time <= QUICK {
            self.quick.insert(analysis);
        } else {
            self.quick.remove(&analysis);
        }
    }

    /// Don't start this one again unless asked to.
    pub fn leave_alone(&mut self, analysis: Analysis) {
        self.quick.remove(&analysis);
    }
}

/// Whose results can be listed beside the graph.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Listed {
    /// What's different between two versions.
    Differences,
    /// Files that change together, though neither imports the other.
    HiddenPairs,
    /// Every pin, with its note.
    Pins,
    /// What looked wrong in the file.
    Problems,
    Tool(Analysis),
    /// The lines that a box found in files.
    Search(NodeId),
}

/// The settings of the tools, for their boxes to change.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Choices {
    /// How many communities to look for: more, smaller ones if it's higher.
    detail: f64,
    /// The column with the groups that nodes should fit in.
    odd_by: Option<usize>,
    /// Links lead to what needs something, not to what's needed.
    reversed: bool,
}

/// What a box says about its tool.
pub(super) struct Summary {
    /// Whether it can work with this network, or why not.
    can: Result<(), &'static str>,
    /// It has found something, or found out that there's nothing.
    has_results: bool,
    /// How far it is, if it's at work.
    progress: Option<f32>,
    /// Something changed since.
    is_stale: bool,
    about: Vec<String>,
    /// The first few results.
    top: Vec<Line>,
}

/// One result: a number, what it's about, and what a click does.
struct Line {
    value: String,
    title: String,
    click: Wish,
}

/// What a tool is called.
pub(super) fn title(analysis: Analysis) -> &'static str {
    match analysis {
        Analysis::Communities => "Communities",
        Analysis::KeyNodes => "Key Nodes",
        Analysis::Odd => "Odd Ones Out",
        Analysis::Dependencies => "Dependencies",
        Analysis::Connect => "Connect",
    }
}

/// What a tool does.
pub(super) fn hint(analysis: Analysis) -> &'static str {
    match analysis {
        Analysis::Communities => "Groups of nodes with more links between them than chance gives",
        Analysis::KeyNodes => "Nodes that much runs through, or that hold parts together",
        Analysis::Odd => "Links and nodes that don't fit their group",
        Analysis::Dependencies => "What depends on what, from the ground up",
        Analysis::Connect => "Link nodes that have details in common",
    }
}

/// Whether a tool can work with a network, or why not.
fn suits(analysis: Analysis, d: &Dataset, has_groups: bool) -> Result<(), &'static str> {
    let (can, or) = match analysis {
        Analysis::Connect => (d.versions.is_none(), "Not in a network with versions"),
        Analysis::Dependencies => (d.file_links() > 0, "Needs links with a direction"),
        _ if d.draw_links.is_empty() => (false, "Needs links"),
        Analysis::Odd => (has_groups, "Needs groups: find communities first"),
        _ => (true, ""),
    };
    can.then_some(()).ok_or(or)
}

impl Dataset {
    /// Whether a tool found something that no longer holds. `None` if it hasn't looked.
    pub fn is_outdated(&self, analysis: Analysis) -> Option<bool> {
        match analysis {
            Analysis::Communities => self.groups.as_ref().map(|g| g.outdated),
            Analysis::KeyNodes => self.keys.as_ref().map(|k| k.outdated),
            Analysis::Odd => self.oddities.as_ref().map(|o| o.outdated),
            Analysis::Dependencies => self.layering.as_ref().map(|l| l.outdated),
            Analysis::Connect => None,
        }
    }

    /// What a tool found no longer holds.
    fn outdate(&mut self, analysis: Analysis) {
        let outdated = match analysis {
            Analysis::Communities => self.groups.as_mut().map(|g| &mut g.outdated),
            Analysis::KeyNodes => self.keys.as_mut().map(|k| &mut k.outdated),
            Analysis::Odd => self.oddities.as_mut().map(|o| &mut o.outdated),
            Analysis::Dependencies => self.layering.as_mut().map(|l| &mut l.outdated),
            Analysis::Connect => None,
        };
        if let Some(outdated) = outdated {
            *outdated = true;
        }
    }

    /// The tool that added a column.
    pub fn maker(&self, column: &str) -> Option<Analysis> {
        let place = self.network.columns.iter().position(|c| c.name == column)?;
        let made = |analysis| match analysis {
            Analysis::Communities => {
                let groups = self.groups.as_ref();
                groups.is_some_and(|g| [g.column, g.certainty].contains(&place))
            }
            Analysis::KeyNodes => self
                .keys
                .as_ref()
                .is_some_and(|k| k.columns.contains(&place)),
            Analysis::Odd => {
                let odd = self.oddities.as_ref();
                odd.is_some_and(|o| o.columns.contains(&place))
            }
            Analysis::Dependencies => {
                let layering = self.layering.as_ref();
                layering.is_some_and(|l| l.columns.contains(&place))
            }
            Analysis::Connect => false,
        };
        Analysis::ALL.into_iter().find(|a| made(*a))
    }
}

impl App {
    /// The column whose groups to compare with: what was chosen, or else the
    /// communities, or else the first with groups.
    fn odd_groups(&self) -> Option<usize> {
        let d = self.dataset.as_ref()?;
        let communities = d.groups.as_ref().map(|g| g.column);
        let first = d.summaries.iter().position(|s| s.kind == Holds::Category);
        self.odd_by.or(communities).or(first)
    }

    /// The tools' settings as they are now.
    pub(super) fn choices(&self) -> Choices {
        Choices {
            detail: self.communities_detail,
            odd_by: self.odd_groups(),
            reversed: self.links_reversed,
        }
    }

    /// Take over what was changed in a box.
    pub(super) fn apply_choices(&mut self, new: Choices) {
        if new.odd_by != self.odd_groups() {
            self.odd_by = new.odd_by;
        }
        self.communities_detail = new.detail;
        self.links_reversed = new.reversed;
    }

    /// Take in which nodes are wired into which tool now.
    pub(super) fn rewire(&mut self, wired: HashMap<Analysis, Nodes>) {
        let Some(d) = &mut self.dataset else { return };
        for (&analysis, nodes) in &wired {
            let made_for = &mut self.analyses.made_for;
            // After opening a project, take what's there as made for what's wired. Except
            // odd ones: a project lets those be found again, among all nodes.
            if analysis == Analysis::Odd && nodes.is_some() && !made_for.contains_key(&analysis) {
                d.outdate(analysis);
            }
            let made_for = made_for.entry(analysis).or_insert_with(|| nodes.clone());
            if made_for != nodes {
                d.outdate(analysis);
            }
        }
        let is_other = wired.get(&Analysis::Connect) != self.analyses.wired.get(&Analysis::Connect);
        self.analyses.wired = wired;
        if is_other {
            self.forget_rule();
        }
    }

    /// Whether a tool found something that doesn't hold any more, or was looking for
    /// something else.
    fn is_stale(&self, analysis: Analysis) -> bool {
        let Some(d) = &self.dataset else { return false };
        let is_other = match analysis {
            Analysis::Communities => {
                let groups = d.groups.as_ref();
                groups.is_some_and(|g| g.search.detail != self.communities_detail)
            }
            Analysis::Odd => {
                let odd = d.oddities.as_ref();
                odd.is_some_and(|o| Some(o.by) != self.odd_groups())
            }
            Analysis::Dependencies => {
                let layering = d.layering.as_ref();
                layering.is_some_and(|l| l.reversed != self.links_reversed)
            }
            Analysis::KeyNodes | Analysis::Connect => false,
        };
        is_other || d.is_outdated(analysis) == Some(true)
    }

    /// Start what was asked for, or what's out of date and quick.
    pub(super) fn refresh_analyses(&mut self, ctx: &egui::Context) {
        let Some(d) = &self.dataset else { return };
        if !self.can_find() || self.bench.is_some() {
            return;
        }
        if let Some(analysis) = self.analyses.next.take() {
            if self.analyses.wired.contains_key(&analysis) {
                self.analyze(ctx, analysis, false);
            }
            return;
        }
        // Wait until things settle: every step of playing or dragging would start one.
        let is_playing = d.versions.as_ref().is_some_and(|v| v.playing)
            || self.timeline.as_ref().is_some_and(|t| t.playing);
        if is_playing || ctx.egui_is_using_pointer() || !self.boxes.on {
            return;
        }
        let has_groups = self.odd_groups().is_some();
        let groups = self.odd_groups().map(|c| d.network.columns[c].name.clone());
        let is_due = |&a: &Analysis| {
            self.analyses.quick.contains(&a)
                && self.analyses.wired.contains_key(&a)
                && suits(a, d, has_groups).is_ok()
                && self.is_stale(a)
                && self.boxes.settles(a, groups.as_deref(), |c| d.maker(c))
        };
        if let Some(analysis) = Analysis::ALL.into_iter().find(is_due) {
            self.analyze(ctx, analysis, true);
        }
    }

    /// Start looking among the nodes wired into a tool's box. By itself, it doesn't
    /// change how things look.
    fn analyze(&mut self, ctx: &egui::Context, analysis: Analysis, by_itself: bool) {
        let Some(within) = self.analyses.wired.get(&analysis).cloned() else {
            return;
        };
        match analysis {
            Analysis::Communities => self.find_communities(ctx, within, by_itself),
            Analysis::KeyNodes => self.find_key_nodes(ctx, within, by_itself),
            Analysis::Odd => {
                if let Some(by) = self.odd_groups() {
                    self.find_odd(ctx, within, by_itself, by);
                }
            }
            Analysis::Dependencies => self.find_layers(ctx, within, by_itself),
            // This one shows what it would do first.
            Analysis::Connect => {}
        }
    }

    /// Use a tool, with a box for it if there's none yet.
    pub(super) fn ask_for(&mut self, analysis: Analysis) {
        self.boxes.add_tool(analysis);
        self.analyses.next = Some(analysis);
    }

    /// What each tool's box has to say.
    pub(super) fn summaries(&self) -> HashMap<Analysis, Summary> {
        let Some(d) = &self.dataset else {
            return HashMap::new();
        };
        let has_groups = self.odd_groups().is_some();
        let boxes = Analysis::ALL
            .into_iter()
            .filter(|a| self.boxes.has_tool(*a));
        let summary = |analysis| {
            let (about, top) = self.found_by(analysis, d);
            let summary = Summary {
                can: suits(analysis, d, has_groups),
                has_results: d.is_outdated(analysis).is_some(),
                progress: self.finding.progress_of(analysis),
                is_stale: self.is_stale(analysis),
                about,
                top,
            };
            (analysis, summary)
        };
        boxes.map(summary).collect()
    }

    /// What a tool found, in a few words, and its first results.
    fn found_by(&self, analysis: Analysis, d: &Dataset) -> (Vec<String>, Vec<Line>) {
        let name = |n: u32| d.network.names[n as usize].clone();
        let mut about = Vec::new();
        // The best nodes by some number.
        let nodes = |nodes: &[u32], column: usize, unit: &str| -> Vec<Line> {
            let values = &d.network.columns[column].values;
            let line = |&n: &u32| Line {
                value: values.show(n) + unit,
                title: name(n),
                click: Wish::GoTo(n),
            };
            nodes.iter().take(MOST_IN_BOX).map(line).collect()
        };
        let top = match analysis {
            Analysis::Communities => {
                let Some(groups) = &d.groups else {
                    return Default::default();
                };
                let count = with_commas(groups.list.len() as u64);
                about.push(match groups.is_chance() {
                    true => format!("{count} found, but hardly better than chance"),
                    false => format!("{count} found, score {:.2}", groups.score),
                });
                let column = &d.network.columns[groups.column].name;
                let line = |g: &crate::groups::Group| Line {
                    value: with_commas(g.size as u64),
                    title: g.name.clone(),
                    click: Wish::Pick(Pick::Community(column.clone(), g.name.clone())),
                };
                groups.list.iter().take(MOST_IN_BOX).map(line).collect()
            }
            Analysis::KeyNodes => {
                let Some(keys) = &d.keys else {
                    return Default::default();
                };
                about.push("Most paths go through".into());
                nodes(keys.top(Measure::Paths), keys.column(Measure::Paths), "%")
            }
            Analysis::Odd => {
                // These would be about links that may be gone.
                let Some(found) = d.oddities.as_ref().filter(|o| !o.outdated) else {
                    return Default::default();
                };
                let (links, nodes) = (&found.odd.links, &found.odd.nodes);
                let count = |n: usize| with_commas(n as u64);
                about.push(format!(
                    "{} odd links, {} odd nodes",
                    count(links.len()),
                    count(nodes.len())
                ));
                let line = |(i, l): (usize, &da_analysis::odd::OddLink)| Line {
                    value: format!("{}.", i + 1),
                    title: format!("{} – {}", name(l.ends[0]), name(l.ends[1])),
                    click: Wish::GoTo(l.ends[0]),
                };
                links
                    .iter()
                    .take(MOST_IN_BOX)
                    .enumerate()
                    .map(line)
                    .collect()
            }
            Analysis::Dependencies => {
                let Some(layering) = &d.layering else {
                    return Default::default();
                };
                let circles = layering.cycles.len();
                let ending = |n: usize| if n == 1 { "" } else { "s" };
                about.push(format!(
                    "{} layer{}, {} circle{}",
                    layering.count,
                    ending(layering.count as usize),
                    with_commas(circles as u64),
                    ending(circles)
                ));
                about.push("Needed by most".into());
                nodes(&layering.most_needed, layering.columns[2], "")
            }
            Analysis::Connect => {
                let (fields, _, words) = self.matching.rule();
                about.push(match fields.is_empty() {
                    true => "Nothing is ticked yet".into(),
                    false => format!("By {}", short(&words)),
                });
                if let Some(rule) = &d.rule {
                    let made = with_commas((d.draw_links.len() - rule.from) as u64);
                    about.push(format!("{made} links made"));
                }
                Vec::new()
            }
        };
        (about, top)
    }

    /// Everything a tool found, beside the graph.
    pub(super) fn found_list(&mut self, ui: &mut egui::Ui, analysis: Analysis) {
        if super::panel::closing_title(ui, title(analysis), "Close this list") {
            self.analyses.listed = None;
        }
        // Each stays scrolled to where it was.
        ui.push_id(title(analysis), |ui| {
            super::scroll_both_ways(ui, |ui| {
                if self.is_stale(analysis) && self.dataset.is_some() {
                    let warning = ui.visuals().warn_fg_color;
                    ui.colored_label(warning, "Something changed since. Run it again.");
                }
                match analysis {
                    Analysis::Communities => self.communities_found(ui),
                    Analysis::KeyNodes => self.keys_found(ui),
                    Analysis::Odd => self.odd_found(ui),
                    Analysis::Dependencies => self.layers_found(ui),
                    Analysis::Connect => self.connect_section(ui),
                }
            });
        });
    }
}

/// A name that isn't too long for a box.
fn short(name: &str) -> String {
    if name.chars().count() <= LONGEST {
        return name.into();
    }
    let start: String = name.chars().take(LONGEST - 1).collect();
    start + "…"
}

impl Controls<'_> {
    /// A tool's settings, and what it found.
    pub fn tool(&mut self, ui: &mut egui::Ui, analysis: Analysis) {
        let Some(summary) = self.summaries.get(&analysis) else {
            return;
        };
        if let Err(why) = summary.can {
            ui.weak(why);
            return;
        }
        ui.add_enabled_ui(!self.busy && summary.progress.is_none(), |ui| {
            let d = self.dataset;
            match analysis {
                Analysis::Communities => {
                    let detail = egui::Slider::new(&mut self.choices.detail, 0.1..=10.0);
                    ui.add(detail.logarithmic(true).max_decimals(2).text("detail"))
                        .on_hover_text("Higher finds more, smaller communities");
                }
                Analysis::Odd => groups_choice(ui, d, &mut self.choices.odd_by),
                Analysis::Dependencies => super::layers::direction(ui, &mut self.choices.reversed),
                Analysis::KeyNodes | Analysis::Connect => {}
            }
        });
        let mut wish = None;
        ui.horizontal(|ui| {
            if analysis == Analysis::Connect {
                if ui.button("Choose Details").clicked() {
                    wish = Some(Wish::List(Listed::Tool(analysis)));
                }
                return;
            }
            if let Some(done) = summary.progress {
                ui.add(egui::ProgressBar::new(done).desired_width(150.0));
                if ui.button("Stop").clicked() {
                    wish = Some(Wish::Stop);
                }
                return;
            }
            let word = match summary.has_results {
                true => "Run Again",
                false => "Run",
            };
            let run = ui.add_enabled(self.can_run, egui::Button::new(word));
            if run.on_hover_text(hint(analysis)).clicked() {
                wish = Some(Wish::Run(analysis));
            }
            if summary.has_results && ui.button("Show All").clicked() {
                wish = Some(Wish::List(Listed::Tool(analysis)));
            }
            if summary.is_stale {
                ui.colored_label(ui.visuals().warn_fg_color, "out of date");
            }
        });
        for line in &summary.about {
            ui.weak(line);
        }
        let width = summary.top.iter().map(|l| l.value.len()).max();
        for line in &summary.top {
            ui.horizontal(|ui| {
                ui.weak(format!("{:>1$}", line.value, width.unwrap_or(0)));
                let link = ui.link(short(&line.title)).on_hover_text(&line.title);
                if link.clicked() {
                    wish = Some(line.click.clone());
                }
            });
        }
        if wish.is_some() {
            self.wish = wish;
        }
    }
}

/// Which column has the groups that nodes should fit in.
fn groups_choice(ui: &mut egui::Ui, d: &Dataset, chosen: &mut Option<usize>) {
    let columns = &d.network.columns;
    let communities = d.groups.as_ref().map(|g| g.column);
    ui.horizontal(|ui| {
        ui.label("Groups");
        egui::ComboBox::from_id_salt("groups")
            .selected_text(chosen.map_or("", |c| &columns[c].name))
            .show_ui(ui, |ui| {
                let widest = details::widest(columns);
                for (i, column) in columns.iter().enumerate() {
                    let is_groups = d.summaries[i].kind == Holds::Category;
                    let is_text = matches!(column.values, Values::Text(_));
                    let is_it = *chosen == Some(i);
                    if is_text
                        && (is_groups || communities == Some(i))
                        && details::line(ui, is_it, &column.name, column.values.example(), widest)
                    {
                        *chosen = Some(i);
                    }
                }
            });
    });
}

impl App {
    /// Choosing what makes links between nodes, and making them.
    fn connect_section(&mut self, ui: &mut egui::Ui) {
        // The button first: below the list, it would often be out of sight.
        self.rule_section(ui);
        self.made_links(ui);
        if self.dataset.as_ref().is_some_and(|d| d.versions.is_none()) {
            ui.separator();
            self.choose_matches(ui);
        }
    }
}
