//! Node graphs in files of their own, to use one with other data. Such a file has the
//! tools, the wires and their settings, but none of the data.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use da_analysis::filter::{Analysis, ColorBy, Filter, SizeBy, Step};
use eframe::egui;
use toml::{Table, Value};

use super::looks::Looks;
use super::switching::Resting;
use super::tools::Tools;
use super::work::Tab;
use super::{App, older};

/// What these files end in.
pub(super) const GRAPH: &str = "graph";
/// No graph comes near this many bytes.
const MOST_BYTES: u64 = 10_000_000;
/// What the list of tools is called in here, and in the text of a project.
const TOOLS: [&str; 2] = ["tools", "boxes"];
/// The settings of the analyses.
const DETAIL: &str = "communities detail";
const REVERSED: &str = "layers reversed";
const ODD_BY: &str = "odd by";
/// The analyses that had found something, one after the other.
const FOUND: &str = "found";
/// The columns it uses that aren't from the data but from its own tools, one per line.
const MADE: &str = "made by tools";

/// A node graph from a file.
#[derive(Debug, PartialEq)]
struct Saved {
    filter: Filter,
    settings: BTreeMap<String, String>,
}

impl Saved {
    fn write(&self) -> Result<String, String> {
        let mut all = Table::try_from(&self.filter).map_err(|e| e.to_string())?;
        if let Some(tools) = all.remove(TOOLS[1]) {
            all.insert(TOOLS[0].into(), tools);
        }
        let settings = self.settings.iter();
        let settings = settings.map(|(name, value)| (name.clone(), Value::String(value.clone())));
        all.insert("settings".into(), Value::Table(settings.collect()));
        let text = toml::to_string(&all).map_err(|e| e.to_string())?;
        Ok(format!("# A node graph from mul.apin.\n\n{text}"))
    }

    fn read(text: &str) -> Result<Self, String> {
        let not_one = || "it isn't a node graph, or it's from a newer version".to_string();
        let mut all: Table = text.parse().map_err(|_| not_one())?;
        let settings = match all.remove("settings") {
            Some(Value::Table(settings)) => settings,
            _ => return Err(not_one()),
        };
        let settings = settings
            .into_iter()
            .filter_map(|(name, value)| match value {
                Value::String(value) => Some((name, value)),
                _ => None,
            });
        let tools = all.remove(TOOLS[0]).ok_or_else(not_one)?;
        all.insert(TOOLS[1].into(), tools);
        let text = toml::to_string(&all).map_err(|_| not_one())?;
        let filter = older::read(&text).ok_or_else(not_one)?;
        filter.check()?;
        Ok(Self {
            filter,
            settings: settings.collect(),
        })
    }
}

/// What's still to be done for a graph that was just opened. Links come first, then what
/// the analyses find, and only then are there all the columns that settings are about.
pub(super) struct Opening {
    /// What the graph's file is called.
    title: String,
    settings: BTreeMap<String, String>,
    /// The analyses that are left.
    to_find: Vec<Analysis>,
    /// Nothing was left to wait for in the last frame.
    is_ready: bool,
}

impl Opening {
    /// Look for nothing more.
    pub fn stop(&mut self) {
        self.to_find.clear();
    }
}

/// The analyses in a graph, so that each comes after those that lead to it.
fn in_order(filter: &Filter) -> Vec<Analysis> {
    let depths = filter.depths();
    let tools = filter.tools.iter().zip(depths);
    let mut found: Vec<(usize, Analysis)> = tools
        .filter_map(|(b, depth)| match b.step {
            Step::Analyze(analysis) => Some((depth, analysis)),
            _ => None,
        })
        .collect();
    // Rust: a stable sort, so those with the same depth stay in the order of the file.
    found.sort_by_key(|(depth, _)| *depth);
    found.into_iter().map(|(_, analysis)| analysis).collect()
}

/// How a file says which analysis it is.
fn word(analysis: Analysis) -> String {
    super::analyses::title(analysis).to_lowercase()
}

impl App {
    /// Save the node graph without the data, after asking where.
    pub(super) fn save_graph(&mut self) {
        let Some(d) = &self.dataset else { return };
        let chosen = rfd::FileDialog::new()
            .add_filter("Node graph", &[GRAPH])
            .set_file_name(format!("{}.{GRAPH}", d.title))
            .save_file();
        let Some(path) = chosen else { return };
        self.error = None;
        self.message = None;
        let written = self
            .graph_to_save()
            .and_then(|saved| saved.write())
            .and_then(|text| std::fs::write(&path, text).map_err(|e| e.to_string()));
        match written {
            Ok(()) => self.message = Some(format!("Saved {}", path.display())),
            Err(e) => self.error = Some(format!("Can't save {}: {e}", path.display())),
        }
    }

    fn graph_to_save(&self) -> Result<Saved, String> {
        let (Some(d), Some(looks)) = (&self.dataset, self.looks()) else {
            return Err("nothing is open".into());
        };
        let mut settings = BTreeMap::new();
        let mut put = |name: &str, value: String| {
            settings.insert(name.to_string(), value);
        };
        let filter = self.tools.to_share(&mut put);
        looks.save(&mut put);
        self.resting.save(&mut put);
        if let Some(t) = &self.timeline {
            put("time width", t.width.to_string());
            put("time builds up", t.building.to_string());
        }
        put(DETAIL, self.communities_detail.to_string());
        put(REVERSED, self.links_reversed.to_string());
        if let Some(by) = self.odd_by {
            put(ODD_BY, d.network.columns[by].name.clone());
        }
        let found = in_order(&filter).into_iter();
        let found = found.filter(|a| d.is_outdated(*a).is_some()).map(word);
        put(FOUND, found.collect::<Vec<_>>().join(", "));
        let used = looks.columns().into_iter().chain(self.tools.look_columns());
        let made: Vec<String> = used.filter(|name| d.made_by(name).is_some()).collect();
        put(MADE, made.join("\n"));
        Ok(Saved { filter, settings })
    }

    /// Ask for a node graph to use with the data that's open.
    pub(super) fn choose_graph(&mut self) {
        let chosen = rfd::FileDialog::new()
            .add_filter("Node graph", &[GRAPH])
            .pick_file();
        if let Some(path) = chosen {
            self.open_graph(&path);
        }
    }

    /// Use the node graph in a file with the data that's open.
    pub(super) fn open_graph(&mut self, path: &Path) {
        self.error = None;
        self.message = None;
        if self.dataset.is_none() {
            self.error = Some("Open some data first, to use the node graph with".into());
            return;
        }
        match read_file(path).and_then(|text| Saved::read(&text)) {
            Ok(saved) => {
                let title = path.file_stem().unwrap_or_default().to_string_lossy();
                self.use_graph(saved, title.into_owned());
            }
            Err(e) => self.error = Some(format!("Can't open {}: {e}", path.display())),
        }
    }

    fn use_graph(&mut self, saved: Saved, title: String) {
        let Saved { filter, settings } = saved;
        let found: Vec<&str> = settings.get(FOUND).map_or("", |s| s).split(", ").collect();
        let to_find = in_order(&filter).into_iter();
        let to_find = to_find.filter(|a| found.contains(&&*word(*a))).collect();
        let looks = self.looks();
        self.tools.replace(Tools::shared(filter, &settings), looks);
        let has_versions = |d: &crate::dataset::Dataset| d.several_versions().is_some();
        if self.dataset.as_ref().is_some_and(has_versions) {
            // That's where to go through them.
            self.tools.add_timeline();
            self.tools.settle();
        }
        self.legends_open.clear();
        self.finding.stop();
        // Those are about the tools there were.
        self.analyses.wired = HashMap::new();
        self.analyses.listed = None;
        let detail = settings.get(DETAIL).and_then(|v| v.parse().ok());
        if let Some(detail) = detail.filter(|v: &f64| v.is_finite()) {
            self.communities_detail = detail.clamp(0.1, 10.0);
        }
        self.links_reversed = settings.get(REVERSED).is_some_and(|v| v == "true");
        self.graph_opening = Some(Opening {
            title,
            settings,
            to_find,
            is_ready: false,
        });
        self.show_tab(Tab::Graph);
    }

    /// Do what's next for a graph that was just opened. Returns whether there was one.
    pub(super) fn step_opening(&mut self, ctx: &egui::Context) -> bool {
        let is_ready = self.can_find() && self.tools.are_worked_out();
        let Some(opening) = &mut self.graph_opening else {
            return false;
        };
        // For two frames, since tools that read columns get to work in between.
        let was_ready = std::mem::replace(&mut opening.is_ready, is_ready);
        if !is_ready || !was_ready {
            if is_ready {
                ctx.request_repaint();
            }
            return true;
        }
        if opening.to_find.is_empty() {
            self.finish_opening(ctx);
            return true;
        }
        opening.is_ready = false;
        let analysis = opening.to_find.remove(0);
        if analysis == Analysis::Odd {
            let by = opening.settings.get(ODD_BY).cloned();
            self.odd_by = by.and_then(|name| self.column_named(&name));
        }
        self.analyze_if_possible(ctx, analysis);
        ctx.request_repaint();
        true
    }

    /// Now that every column is there, arrange everything and say what's missing.
    fn finish_opening(&mut self, ctx: &egui::Context) {
        let (Some(opening), Some(now)) = (self.graph_opening.take(), self.looks()) else {
            return;
        };
        let settings = &opening.settings;
        self.resting = Resting::read(settings, now.clone());
        let looks = Looks::read(settings, now);
        let columns = looks.columns().into_iter().chain(self.tools.look_columns());
        // Tools that couldn't make theirs say so themselves.
        let made = settings.get(MADE).map_or("", |names| names);
        let mut missing: Vec<String> = columns
            .filter(|name| !made.lines().any(|m| m == name))
            .filter(|name| self.column_named(name).is_none())
            .collect();
        missing.sort();
        missing.dedup();
        if let Some(d) = &self.dataset {
            let looks = looks.that_fit(d);
            self.apply_looks(ctx, &looks, false);
        }
        if let Some(t) = &mut self.timeline {
            let width = settings.get("time width").and_then(|v| v.parse().ok());
            if let Some(width) = width.filter(|v: &f64| v.is_finite()) {
                t.width = width.clamp(*t.widths().start(), *t.widths().end());
            }
            t.building = settings.get("time builds up").is_none_or(|v| v != "false");
        }
        self.recolor();
        let title = &opening.title;
        self.message = Some(match missing.is_empty() {
            true => format!("Using the node graph {title}"),
            false => format!(
                "Using the node graph {title}. This data has no {}",
                missing.join(", ")
            ),
        });
    }
}

impl Tools {
    /// The columns that decide colors and sizes. Tools for that don't say if one is missing.
    fn look_columns(&self) -> Vec<String> {
        let (filter, _) = self.filter();
        let mut names = Vec::new();
        for tool in filter.tools {
            if let Step::Appearance(look) = tool.step {
                if let ColorBy::Column(name) = look.color {
                    names.push(name);
                }
                if let SizeBy::Column(name) = look.size {
                    names.push(name);
                }
            }
        }
        names
    }
}

fn read_file(path: &Path) -> Result<String, String> {
    let size = std::fs::metadata(path).map_err(|e| e.to_string())?.len();
    if size > MOST_BYTES {
        return Err("it's too large for a node graph".into());
    }
    std::fs::read_to_string(path).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use da_analysis::filter::{Placed, Show, Wire};

    use super::*;

    fn graph(steps: Vec<Step>, wires: &[(usize, usize)]) -> Saved {
        let place = |(i, step)| Placed::new([i as f32 * 100.0, 5.0], step);
        let wire = |&(from, to): &(usize, usize)| Wire { from, to, input: 0 };
        let settings = [("arrangement", "axes"), ("axis y", "column||even|layer")];
        Saved {
            filter: Filter {
                tools: steps.into_iter().enumerate().map(place).collect(),
                wires: wires.iter().map(wire).collect(),
            },
            settings: settings.map(|(a, b)| (a.into(), b.into())).into(),
        }
    }

    #[test]
    fn graphs_come_back_as_they_were() {
        let end = Step::Show(Show::FadeRest);
        let saved = graph(
            vec![Step::Data, Step::Folder("src".into()), end],
            &[(0, 1), (1, 2)],
        );
        let text = saved.write().unwrap();
        assert!(
            text.contains("[[tools]]") && !text.contains("box"),
            "{text}"
        );
        assert_eq!(Saved::read(&text), Ok(saved));
    }

    #[test]
    fn refuses_what_is_no_graph() {
        for text in [
            "",
            "id,name\n1,a\n",
            "[settings]\n",
            "tools = 3\n[settings]\n",
        ] {
            assert!(Saved::read(text).is_err(), "{text}");
        }
        // Around in a circle.
        let step = || Step::Folder("a".into());
        let around = graph(vec![step(), step()], &[(0, 1), (1, 0)]);
        assert!(Saved::read(&around.write().unwrap()).is_err());
    }

    #[test]
    fn analyses_go_in_the_order_of_the_wires() {
        let (first, then) = (Analysis::Dependencies, Analysis::Communities);
        let steps = vec![Step::Analyze(then), Step::Data, Step::Analyze(first)];
        let saved = graph(steps, &[(1, 2), (2, 0)]);
        assert_eq!(in_order(&saved.filter), [first, then]);
    }
}
