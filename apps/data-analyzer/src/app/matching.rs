//! Connecting the selected node to others with similar details. Ticks belong to
//! the details, not the node, so they stay while going from node to node.

use std::collections::{BTreeMap, HashSet};

use da_analysis::alike::{Alike, Field, Source, Unit, combine, strongest};
use da_core::Network;
use da_render::ChosenLink;
use eframe::egui;

use super::App;
use super::rule::{describe, is_drawn};
use crate::colour::{COLOURS, GONE_LINK, NEW_LINK, OTHER};
use crate::dataset::Dataset;

/// Most lines drawn to matches. More would only make a solid blob.
const MAX_LINES: usize = 2_000;
/// Most links drawn that are different between two versions.
const MAX_CHANGED: usize = 20_000;
/// Most matches listed in the panel.
const MAX_LISTED: usize = 100;
/// Longest value shown in the panel; pointing at it shows the rest.
const MAX_VALUE: usize = 200;
/// How far apart times may be, in seconds, and what to call that.
const GAPS: [(f64, &str); 9] = [
    (0.0, "the same moment"),
    (60.0, "1 minute"),
    (600.0, "10 minutes"),
    (3_600.0, "1 hour"),
    (21_600.0, "6 hours"),
    (86_400.0, "1 day"),
    (604_800.0, "1 week"),
    (2_592_000.0, "30 days"),
    (31_536_000.0, "1 year"),
];

/// One detail, and what it finds for the selected node.
struct Choice {
    field: Field,
    title: String,
    /// Its colour's place in [`COLOURS`] while it's ticked.
    ticked: Option<usize>,
    /// The nodes that match. `None` if the selected node has no value for this.
    found: Option<Vec<u32>>,
}

/// Which details connect the selected node to others.
#[derive(Default)]
pub(super) struct Matching {
    choices: Vec<Choice>,
    /// Whether nodes have to match on everything ticked, instead of anything.
    all: bool,
    /// The nodes that match on what's ticked, most alike first.
    pub alike: Vec<Alike>,
    /// How many of them could be drawn just now, and how many are.
    lines: (usize, usize),
}

impl Matching {
    /// Start with nothing ticked.
    pub fn new(dataset: &Dataset) -> Self {
        let columns = &dataset.network.columns;
        let choice = |&field: &Field| Choice {
            field,
            title: match field.source {
                Source::Column(column) => columns[column].name.clone(),
                Source::Place { .. } => "place".into(),
            },
            ticked: None,
            found: None,
        };
        // Being placed with the same certainty, being as important or needing as many, says nothing
        // about two nodes.
        let certainty = dataset.groups.iter().map(|g| g.certainty);
        let important = dataset.keys.iter().flat_map(|k| k.columns);
        let needs = dataset
            .layering
            .iter()
            .flat_map(|l| l.columns[1..].to_vec());
        let odd = dataset.oddities.iter().flat_map(|o| o.columns);
        let counted = certainty.chain(important).chain(needs).chain(odd);
        let senseless: Vec<Source> = counted.map(Source::Column).collect();
        let makes_sense = |field: &&Field| !senseless.contains(&field.source);
        Self {
            choices: dataset
                .fields
                .iter()
                .filter(makes_sense)
                .map(choice)
                .collect(),
            ..Self::default()
        }
    }

    /// Compare a node's every detail with all others.
    fn scan(&mut self, network: &Network, node: Option<u32>) {
        for choice in &mut self.choices {
            choice.found = node.and_then(|n| choice.field.matches(network, n));
        }
        self.combine(network.names.len());
    }

    /// Work out who matches on what's ticked.
    fn combine(&mut self, count: usize) {
        let ticked = self.choices.iter().filter(|c| c.ticked.is_some());
        // A detail this node doesn't have matches nobody.
        let found: Vec<&[u32]> = ticked.map(|c| c.found.as_deref().unwrap_or(&[])).collect();
        self.alike = combine(&found, self.all, count);
    }

    /// Tick or untick a detail. Ticking gives it the first colour not in use.
    fn tick(&mut self, index: usize, on: bool) {
        let is_free = |colour: &usize| self.choices.iter().all(|c| c.ticked != Some(*colour));
        let colour = (0..).find(is_free);
        self.choices[index].ticked = colour.filter(|_| on);
    }

    fn ticked(&self) -> impl Iterator<Item = &Choice> {
        self.choices.iter().filter(|c| c.ticked.is_some())
    }

    /// What's ticked, whether nodes have to match on all of it, and that in words.
    pub fn rule(&self) -> (Vec<Field>, bool, String) {
        let fields = self.ticked().map(|c| c.field).collect();
        let words = self.ticked().map(|c| describe(&c.title, &c.field, &GAPS));
        let between = if self.all { " and " } else { " or " };
        let words = words.collect::<Vec<_>>().join(between);
        (fields, self.all, words)
    }

    /// Lines from a node to its matches that `is_shown`.
    fn lines(&mut self, node: u32, is_shown: impl Fn(u32) -> bool) -> Vec<ChosenLink> {
        let shown: Vec<Alike> = self
            .alike
            .iter()
            .copied()
            .filter(|a| is_shown(a.node))
            .collect();
        let drawn = strongest(&shown, MAX_LINES);
        self.lines = (shown.len(), drawn.len());
        // The more there are, the fainter, but always there.
        let opacity = (4.0 / (drawn.len().max(1) as f32).sqrt()).clamp(0.09, 0.9);
        let opacity = (opacity * 255.0) as u8;
        let colours: Vec<[u8; 3]> = self.ticked().map(|c| colour(c.ticked)).collect();
        let line = |a: &Alike| {
            let [r, g, b] = colours[a.field];
            ChosenLink {
                ends: [node, a.node],
                color: [r, g, b, opacity],
                faded: [false; 2],
            }
        };
        // The most alike last, so they're on top.
        drawn.iter().rev().map(line).collect()
    }

    /// Write down what's ticked, for project files.
    pub fn save(&self, mut put: impl FnMut(&str, String)) {
        for (i, c) in self.ticked().enumerate() {
            let kind = match c.field.source {
                Source::Column(_) => "column",
                Source::Place { .. } => "place",
            };
            let text = format!("{kind}|{}|{}", c.field.within, c.title);
            put(&format!("match {i}"), text);
        }
        if self.all {
            put("match all", "true".into());
        }
    }

    /// The reverse of [`Self::save`]. Skips anything senseless.
    pub fn restore(&mut self, view: &BTreeMap<String, String>) {
        self.all = view.get("match all").is_some_and(|v| v == "true");
        for i in 0..self.choices.len() {
            let Some(text) = view.get(&format!("match {i}")) else {
                break;
            };
            let parts: Vec<&str> = text.splitn(3, '|').collect();
            let [kind, within, title] = parts[..] else {
                continue;
            };
            let is_it = |c: &Choice| {
                let is_place = matches!(c.field.source, Source::Place { .. });
                c.title == title && is_place == (kind == "place")
            };
            if let Some(index) = self.choices.iter().position(is_it) {
                let within = within.parse().ok();
                let within = within.filter(|w: &f64| w.is_finite() && *w >= 0.0);
                let field = &mut self.choices[index].field;
                if field.unit != Unit::Words {
                    field.within = within.unwrap_or(field.within);
                }
                self.tick(index, true);
            }
        }
    }
}

/// Past the last colour, details share grey.
fn colour(place: Option<usize>) -> [u8; 3] {
    let colour = place.and_then(|p| COLOURS.get(p).copied());
    colour.unwrap_or(OTHER)
}

impl App {
    /// Compare the selected node with the others, and draw what's ticked.
    pub(super) fn scan(&mut self) {
        if let Some(d) = &self.dataset {
            self.matching.scan(&d.network, self.selected);
        }
        self.gather_again();
        self.connect();
    }

    /// Draw the selected node's links, and lines to its matches.
    pub(super) fn connect(&mut self) {
        let mut chosen = Vec::new();
        if let (Some(n), Some(d)) = (self.selected, &self.dataset) {
            let time = self.timeline.as_ref();
            let is_shown = |n: u32| d.is_shown(n) && time.is_none_or(|t| t.shows(n));
            chosen = self.matching.lines(n, is_shown);
            // Real links last, so they're on top. Those that are lines already keep
            // their colour, which says why they're there.
            let drawn: HashSet<u32> = chosen.iter().map(|l| l.ends[1]).collect();
            let g = &d.network.graph;
            let ids = g.outgoing(n).iter().chain(g.incoming(n));
            let links = ids.map(|&id| g.links()[id as usize]);
            let others = links.filter(|&ends| !is_drawn(&drawn, n, ends));
            chosen.extend(others.map(|ends| ChosenLink {
                ends,
                color: [0; 4],
                faded: [false; 2],
            }));
        }
        // Of several nodes, those between them first, in case there are too many.
        if let Some(d) = self
            .dataset
            .as_ref()
            .filter(|_| !self.several.nodes.is_empty())
        {
            let mut inside = vec![false; d.network.names.len()];
            for &n in &self.several.nodes {
                inside[n as usize] = true;
            }
            for wanted in [2, 1] {
                let count = |ends: &[u32; 2]| ends.iter().filter(|&&n| inside[n as usize]).count();
                let links = d.network.graph.links().iter().copied();
                let links = links.filter(|ends| count(ends) == wanted);
                let room = MAX_CHANGED - chosen.len();
                chosen.extend(links.take(room).map(|ends| ChosenLink {
                    ends,
                    color: [0; 4],
                    faded: [false; 2],
                }));
            }
        }
        // Of a folder, those that lead out of it.
        if let Some(c) = &self.container {
            let links = c.crossing.iter().take(MAX_CHANGED);
            chosen.extend(links.map(|&ends| ChosenLink {
                ends,
                color: [0; 4],
                faded: [false; 2],
            }));
        }
        // What a search or the node graph leaves out. Not the selected nodes: their own
        // links should still be seen to begin there.
        let is_faded = |n: u32| !self.is_chosen(n) && !self.stands_out(n);
        // When comparing, links that came or went stand out: all of them, or those
        // of what's selected.
        let compared = self.dataset.as_ref().and_then(|d| d.compared());
        if let Some(c) = compared.filter(|_| self.colouring.by_change) {
            let is_it = |ends: &[u32; 2]| match (self.selected, &self.container) {
                (Some(node), _) => ends.contains(&node),
                (_, Some(c)) => ends.iter().any(|&n| c.inside[n as usize]),
                _ if self.several.nodes.is_empty() => true,
                _ => ends.iter().any(|&n| self.several.has(n)),
            };
            let changed = c.changed_links().filter(|(ends, _)| is_it(ends));
            let mut changed: Vec<_> = changed.collect();
            // Those between faded nodes only if there's room, and under the rest.
            changed.sort_by_key(|(ends, _)| ends.iter().filter(|&&n| is_faded(n)).count());
            changed.truncate(MAX_CHANGED);
            chosen.retain(|l| c.is_new(l.ends).is_none());
            chosen.extend(changed.into_iter().rev().map(|(ends, is_new)| {
                let [r, g, b] = if is_new { NEW_LINK } else { GONE_LINK };
                ChosenLink {
                    ends,
                    color: [r, g, b, 255],
                    faded: [false; 2],
                }
            }));
        }
        for link in &mut chosen {
            link.faded = link.ends.map(is_faded);
        }
        self.renderer.set_chosen_links(&self.gpu.device, &chosen);
        self.stale = true;
    }

    /// Everything known about the selected node, each detail with a tick box to
    /// connect it to others.
    pub(super) fn details(&mut self, ui: &mut egui::Ui, node: u32) {
        let Some(d) = &self.dataset else { return };
        let network = &d.network;
        if self.matching.choices.is_empty() {
            return;
        }
        ui.weak("Tick a detail to connect nodes that share it.");
        let mut ticks = None;
        // Which detail got another idea of "near".
        let mut moved = None;
        for (i, choice) in self.matching.choices.iter_mut().enumerate() {
            let value = match choice.field.source {
                Source::Column(column) => network.columns[column].values.show(node),
                Source::Place {
                    latitude,
                    longitude,
                } => {
                    let show = |column: usize| network.columns[column].values.show(node);
                    let (lat, lon) = (show(latitude), show(longitude));
                    if lat.is_empty() && lon.is_empty() {
                        String::new()
                    } else {
                        format!("{lat}, {lon}")
                    }
                }
            };
            let mut on = choice.ticked.is_some();
            // Details it doesn't have only matter if they're holding things up.
            if value.is_empty() && !on {
                continue;
            }
            let count = choice.found.as_ref().map(Vec::len);
            ui.horizontal_top(|ui| {
                // Near matches are worth a look even if there are none yet.
                let can_match = count != Some(0) || choice.field.unit != Unit::Words;
                if ui
                    .add_enabled(on || can_match, egui::Checkbox::without_text(&mut on))
                    .clicked()
                {
                    ticks = Some((i, on));
                }
                let mut text = egui::text::LayoutJob::default();
                let mut add = |words: &str, colour: egui::Color32| {
                    let font = egui::TextStyle::Body.resolve(ui.style());
                    text.append(words, 0.0, egui::TextFormat::simple(font, colour));
                };
                let (weak, normal) = (ui.visuals().weak_text_color(), ui.visuals().text_color());
                let [r, g, b] = colour(choice.ticked);
                let title = match choice.ticked {
                    Some(_) => egui::Color32::from_rgb(r, g, b),
                    None => weak,
                };
                add(&format!("{}: ", choice.title), title);
                let short: String = value.chars().take(MAX_VALUE).collect();
                let is_cut = short.len() < value.len();
                add(&short, normal);
                add(if is_cut { "… " } else { " " }, normal);
                match count {
                    None => add("missing", weak),
                    Some(0) => add("(no others)", weak),
                    Some(1) => add("(1 other)", weak),
                    Some(n) => add(&format!("({n} others)"), weak),
                }
                let label = ui.add(egui::Label::new(text).wrap());
                if is_cut {
                    label.on_hover_text(value);
                }
            });
            let has_gap = choice.field.unit != Unit::Words;
            if choice.ticked.is_some() && has_gap && nearness(ui, i, &mut choice.field) {
                moved = Some(i);
            }
        }
        // Not using `network` here, which would keep the app borrowed.
        let mut changed = self.any_or_all(ui);
        let Some(d) = &self.dataset else { return };
        let network = &d.network;
        if let Some((i, on)) = ticks {
            self.matching.tick(i, on);
            changed = true;
        }
        if let Some(i) = moved {
            let choice = &mut self.matching.choices[i];
            choice.found = choice.field.matches(network, node);
            changed = true;
        }
        if changed {
            self.matching.combine(network.names.len());
            self.forget_rule();
            self.connect();
            if self.auto_frame {
                self.fit();
            }
        }
        self.matches(ui);
    }

    /// Every detail with a tick box, whichever node is selected, for a rule.
    pub(super) fn choose_matches(&mut self, ui: &mut egui::Ui) {
        if self.matching.choices.is_empty() {
            ui.weak("Nodes have no details to compare.");
            return;
        }
        ui.weak("Tick details that linked nodes should share.");
        let mut ticks = None;
        let mut changed = false;
        for (i, choice) in self.matching.choices.iter_mut().enumerate() {
            let mut on = choice.ticked.is_some();
            if ui.checkbox(&mut on, &choice.title).clicked() {
                ticks = Some((i, on));
            }
            let has_gap = choice.field.unit != Unit::Words;
            if choice.ticked.is_some() && has_gap {
                changed |= nearness(ui, i, &mut choice.field);
            }
        }
        changed |= self.any_or_all(ui);
        if let Some((i, on)) = ticks {
            self.matching.tick(i, on);
            changed = true;
        }
        if changed {
            self.forget_rule();
            // The selected node may match others now.
            self.scan();
        }
    }

    /// Whether nodes have to match on anything ticked or everything. Returns whether
    /// that changed.
    fn any_or_all(&mut self, ui: &mut egui::Ui) -> bool {
        let before = self.matching.all;
        if self.matching.ticked().count() > 1 {
            let all = &mut self.matching.all;
            ui.horizontal(|ui| {
                ui.label("Match");
                ui.selectable_value(all, false, "any");
                ui.selectable_value(all, true, "all")
                    .on_hover_text("Only nodes that match on everything ticked");
            });
        }
        self.matching.all != before
    }

    /// The nodes that match, to go to.
    fn matches(&mut self, ui: &mut egui::Ui) {
        let m = &self.matching;
        if m.ticked().next().is_none() {
            return;
        }
        let (shown, drawn) = m.lines;
        let total = m.alike.len();
        if shown < total {
            ui.weak(format!("{} of these aren't shown just now.", total - shown));
        }
        if drawn < shown {
            ui.weak(format!(
                "Lines go to {drawn} of {shown}: the most alike, then an even sample."
            ));
        }
        self.rule_section(ui);
        // Making links changes nothing about who matches.
        let (Some(d), m) = (&self.dataset, &self.matching) else {
            return;
        };
        let mut go = None;
        egui::CollapsingHeader::new(format!("Matches ({total})"))
            .id_salt("matches")
            .default_open(true)
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt("matches")
                    .max_height(160.0)
                    .show(ui, |ui| {
                        for a in m.alike.iter().take(MAX_LISTED) {
                            if ui.link(&d.network.names[a.node as usize]).clicked() {
                                go = Some(a.node);
                            }
                        }
                        if total > MAX_LISTED {
                            ui.weak(format!("and {} more", total - MAX_LISTED));
                        }
                    });
            });
        if let Some(node) = go {
            self.go_to(node);
            if let Some(table) = &mut self.table {
                table.scroll_to(node);
            }
        }
    }
}

/// How far apart values may be. Returns whether that changed.
fn nearness(ui: &mut egui::Ui, i: usize, field: &mut Field) -> bool {
    let before = field.within;
    let limits = 0.0..=f64::MAX;
    ui.horizontal(|ui| {
        ui.add_space(24.0);
        match field.unit {
            Unit::Words => {}
            Unit::Number => {
                ui.label("within");
                let speed = (field.within / 50.0).max(0.01);
                ui.add(
                    egui::DragValue::new(&mut field.within)
                        .range(limits)
                        .speed(speed),
                );
            }
            Unit::Kilometres => {
                ui.label("within");
                let value = egui::DragValue::new(&mut field.within);
                ui.add(value.range(0.0..=20_100.0).speed(1.0).suffix(" km"));
            }
            Unit::Seconds => {
                ui.label("within");
                let known = GAPS.iter().find(|g| g.0 == field.within);
                let name = known.map_or(format!("{} seconds", field.within), |g| g.1.into());
                egui::ComboBox::from_id_salt(("within", i))
                    .selected_text(name)
                    .show_ui(ui, |ui| {
                        for (gap, name) in GAPS {
                            ui.selectable_value(&mut field.within, gap, name);
                        }
                    });
            }
        }
    });
    field.within != before
}

#[cfg(test)]
mod tests {
    use da_core::{Column, Graph, Values};

    use super::*;

    fn example() -> (Dataset, Matching) {
        let words = |v: [&str; 5]| Values::Text(v.map(String::from).to_vec());
        let column = |name: &str, values| Column {
            name: name.into(),
            values,
        };
        let network = Network::new(
            Graph::new(5, vec![]).unwrap(),
            (0..5).map(|i| i.to_string()).collect(),
            vec![],
            vec![
                column("shape", words(["disk", "disk", "disk", "disk", ""])),
                column("city", words(["Rome", "Rome", "Oslo", "", "Rome"])),
                column(
                    "size",
                    Values::Number((0..5).map(|n| Some(n.into())).collect()),
                ),
            ],
        );
        let d = Dataset::new("x".into(), network.unwrap(), vec![[0.0; 4]; 5]);
        let m = Matching::new(&d);
        (d, m)
    }

    fn nodes(m: &Matching) -> Vec<u32> {
        m.alike.iter().map(|a| a.node).collect()
    }

    #[test]
    fn ticks_decide_who_matches() {
        let (d, mut m) = example();
        m.scan(&d.network, Some(0));
        assert!(m.alike.is_empty());
        m.tick(0, true);
        m.tick(1, true);
        m.scan(&d.network, Some(0));
        // Node 1 shares both, node 4 the rarer city, the others the shape.
        assert_eq!(nodes(&m), [1, 4, 2, 3]);
        let lines = m.lines(0, |n| n != 3);
        assert_eq!(m.lines, (3, 3));
        assert_eq!(lines[1].ends, [0, 4]);
        assert_eq!(lines[1].color[..3], COLOURS[1]);
        assert_eq!(lines[0].color[..3], COLOURS[0]);
        assert_eq!(m.rule().2, "shape or city");
        m.all = true;
        assert_eq!(m.rule().2, "shape and city");
        m.scan(&d.network, Some(0));
        assert_eq!(nodes(&m), [1]);
        // Node 3 has no city, so nobody matches it on everything.
        m.scan(&d.network, Some(3));
        assert!(m.alike.is_empty());
        m.scan(&d.network, None);
        assert!(m.alike.is_empty());
    }

    #[test]
    fn colours_are_reused() {
        let (_, mut m) = example();
        m.tick(0, true);
        m.tick(1, true);
        m.tick(0, false);
        m.tick(2, true);
        let colours: Vec<_> = m.choices.iter().map(|c| c.ticked).collect();
        assert_eq!(colours, [None, Some(1), Some(0)]);
        assert_eq!(colour(Some(99)), OTHER);
    }

    #[test]
    fn ticks_survive_saving() {
        let (d, mut m) = example();
        m.tick(1, true);
        m.tick(2, true);
        m.choices[2].field.within = 1.5;
        m.all = true;
        let mut view = BTreeMap::new();
        m.save(|name, value| {
            view.insert(name.to_string(), value);
        });
        let mut again = Matching::new(&d);
        again.restore(&view);
        assert!(again.all);
        let ticked: Vec<_> = again
            .ticked()
            .map(|c| (&c.title[..], c.field.within))
            .collect();
        assert_eq!(ticked, [("city", 0.0), ("size", 1.5)]);
        // Nonsense is skipped.
        view.insert("match 0".into(), "column|-5|gone".into());
        view.insert("match 1".into(), "column|NaN|size".into());
        let mut again = Matching::new(&d);
        let usual = again.choices[2].field.within;
        again.restore(&view);
        let ticked: Vec<_> = again
            .ticked()
            .map(|c| (&c.title[..], c.field.within))
            .collect();
        assert_eq!(ticked, [("size", usual)]);
    }
}
