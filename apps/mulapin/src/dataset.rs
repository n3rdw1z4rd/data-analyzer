//! A network made ready to show, from a file or generated.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use da_analysis::alike::{self, Field};
use da_analysis::axes::{Axis, Part};
use da_analysis::extract;
use da_analysis::filter::{Appearance, ColorBy, Effect, Filter, Placed, Show, SizeBy, Step, Wire};
use da_analysis::folders::{self, Folder};
use da_analysis::gradient::Gradient;
use da_analysis::linking::{Linker, Own, Part as LinkPart, PointsTo};
use da_analysis::orbits;
use da_analysis::place::{self, Places};
use da_core::History;
use da_core::generate::Planted;
use da_core::history::LinkSpan;
use da_core::order::alphabetical;
use da_core::repository::Repository;
use da_core::sample::Sample;
use da_core::{Column, Network, Summary, Values};
use da_io::versions::{HistoryImport, is_in_git};
use da_io::{Problems, Project, Rows, TableChoice, Tables, title_of};
use glam::Vec3;

use crate::app::looks::globe_in;
use crate::app::older;
use crate::app::values::{self, Extracted};
use crate::color::Coloring;
use crate::columns;
use crate::comparison::Compared;
use crate::dependencies::Layering;
use crate::groups::Groups;
use crate::key_nodes::KeyNodes;
use crate::links::{HAS_LINKS, own_part};
use crate::oddities::Oddities;
use crate::pins::Pins;
use crate::repository::FileInfo;
use crate::rescue;
use crate::scale::Scale;
use crate::sources;
use crate::versions::Versions;

/// The ending of saved projects.
pub const PROJECT: &str = "network";
/// Says in project files whether links have no direction.
pub const UNDIRECTED: &str = "undirected links";
/// The busiest nodes, which get their names shown.
const LANDMARKS: usize = 40;

/// The usual tools with room for the axes.
fn tools_with_axes() -> Filter {
    let look = Step::Appearance(Appearance::first());
    let steps = [
        (0.0, Step::Data),
        (240.0, Step::Layout),
        (625.0, look),
        (1010.0, Step::Show(Show::FadeRest)),
    ];
    let wires = (1..steps.len()).map(|to| Wire {
        from: to - 1,
        to,
        input: 0,
    });
    Filter {
        wires: wires.collect(),
        tools: steps.map(|(x, step)| Placed::new([x, 0.0], step)).into(),
    }
}

/// A node graph as a project would have it.
fn as_view(filter: &Filter) -> BTreeMap<String, String> {
    let text = toml::to_string(filter).expect("plain tools can be written down");
    let yes = || "true".to_string();
    let view = [
        ("node graph", text),
        ("node graph has settings", yes()),
        ("node graph has tools", yes()),
        (HAS_LINKS, yes()),
        ("node graph by hand", "false".into()),
    ];
    view.map(|(k, v)| (k.to_string(), v)).into()
}

/// The solar system. Where it's from is in the folder next to it.
const SOLAR_SYSTEM: &[u8] = include_bytes!("../../../examples/solar-system/solar-system.csv");

/// Six thousand years of trade. Where it's from is in the folder next to it.
const GLOBAL_TRADE: &str = include_str!("../../../examples/global-trade/global-trade.json");

/// What comes with the app: what it's called, and how to open it.
pub const EXAMPLES: [(&str, Source); 2] = [
    ("Global Trade", Source::GlobalTrade),
    ("Solar System", Source::SolarSystem),
];

/// Where to get a network.
#[derive(Clone, Debug)]
pub enum Source {
    /// Make up rows without links.
    Sample(Sample),
    /// The solar system, which comes with the app.
    SolarSystem,
    /// Trade routes since 4000 BCE, which come with the app.
    GlobalTrade,
    /// Make up a network with links, to measure speed.
    Generate(Planted),
    /// Import a file, or open a project.
    File(PathBuf),
    /// Import a table, saying how to read it.
    Table(PathBuf, TableChoice),
    /// Import several files as versions of one network.
    Versions(Vec<PathBuf>),
    /// Import every version of a file that its Git repository has.
    Git(PathBuf, TableChoice),
    /// Read the files in a folder. Its history only if there's nothing else.
    Repository(PathBuf),
    /// Read the folder that's open once more, with or without its history.
    // Rust: boxed, because one variant shouldn't make all of them large.
    Again(Box<Again>),
    /// Go on with a session that was kept, and whether something in it wasn't saved.
    Kept(PathBuf, bool),
}

/// Where a project says what names are called, if that's not just "name".
pub const NAMES_ARE: &str = "names are";

/// Names as what's in a column: numbers if every one of them is written just like its number.
fn as_values(names: &[String]) -> Values {
    let number = |name: &String| {
        let number: f64 = name.parse().ok()?;
        (number.to_string() == *name).then_some(Some(number))
    };
    // Rust: collecting into an `Option` stops at the first name that isn't a number.
    let numbers: Option<Vec<Option<f64>>> = names.iter().map(number).collect();
    match numbers {
        Some(numbers) => Values::Number(numbers),
        None => Values::Text(names.iter().collect()),
    }
}

/// The folder that's open, to be read once more.
#[derive(Clone, Debug)]
pub struct Again {
    /// Where it is.
    pub folder: PathBuf,
    /// Read its history too.
    pub with_history: bool,
    /// What stays the same.
    pub title: String,
    pub saved_at: Option<PathBuf>,
    pub rescued: bool,
    pub view: BTreeMap<String, String>,
}

/// What decided where the nodes are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Arrangement {
    /// Their links, or whoever made the file.
    Links,
    /// Their latitude and longitude.
    Globe,
    /// Columns along x, y and z.
    Axes,
    /// Nothing, for lack of anything better: they're scattered at random.
    Scattered,
    /// Nothing, because someone wants that. New links don't change it.
    Random,
    /// The folders they're in, for files.
    Folders,
    /// Their orbits, for planets and the like.
    Orbits,
}

/// What decides where nodes go in one direction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Along {
    /// Nothing: they're all level.
    Flat,
    /// Nothing either, but they're spread out.
    Random,
    /// Their links.
    Links,
    /// A column.
    Column {
        /// Which one.
        column: usize,
        /// Which part, if it holds dates.
        part: Part,
        /// Whether powers of ten are equally far apart.
        log: bool,
    },
}

/// A column laid out along one direction.
pub struct Lane {
    /// What to call it.
    pub title: String,
    at: Vec<Option<f32>>,
    /// It goes this far either side of the middle.
    pub half: f32,
    /// Where the other axes cross it, from -1 to 1.
    origin: f32,
    /// Places worth marking, from -1 to 1, and their labels.
    pub ticks: Vec<(f32, String)>,
}

impl Arrangement {
    /// The word for it in project files.
    pub fn word(self) -> &'static str {
        match self {
            Self::Links => "links",
            Self::Globe => "globe",
            Self::Axes => "axes",
            Self::Scattered => "scattered",
            Self::Random => "random",
            Self::Folders => "folders",
            Self::Orbits => "orbits",
        }
    }

    /// The reverse of [`Self::word`].
    pub fn from_word(word: &str) -> Option<Self> {
        let all = [
            Self::Links,
            Self::Globe,
            Self::Axes,
            Self::Scattered,
            Self::Random,
            Self::Folders,
            Self::Orbits,
        ];
        all.into_iter().find(|a| a.word() == word)
    }
}

/// A range without anything in it yet.
const NOTHING: (f64, f64) = (f64::INFINITY, f64::NEG_INFINITY);

/// A range that also has these numbers in it.
fn range(numbers: &[Option<f64>], known: (f64, f64)) -> (f64, f64) {
    let numbers = numbers.iter().flatten();
    numbers.fold(known, |(low, high), &n| (low.min(n), high.max(n)))
}

/// How large a node is by its links.
fn radius(network: &Network, node: u32) -> f32 {
    0.12 + 0.07 * (network.degree(node) as f32).sqrt()
}

/// What a network's links decide about how it's drawn.
pub struct Looks {
    radii: Vec<f32>,
    draw_links: Vec<[u32; 2]>,
    landmarks: Vec<u32>,
    unlinked: usize,
}

/// How large nodes are if none has a link.
const ALONE: f32 = 0.25;
/// The smallest and largest size to choose for nodes, where 1 is [`ALONE`].
pub const LEAST_SIZE: f32 = 0.1;
pub const MOST_SIZE: f32 = 20.0;

impl Looks {
    /// Takes a moment for a big network.
    pub fn new(network: &Network) -> Self {
        let nodes = 0..network.graph.node_count();
        let radii = match network.graph.links().is_empty() {
            // There are no larger ones to stand out from, and tiny dots hardly have a color.
            true => vec![ALONE; network.names.len()],
            false => nodes.clone().map(|n| radius(network, n)).collect(),
        };

        let strength = |id: u32| network.strength[id as usize];
        let mut order: Vec<u32> = (0..network.strength.len() as u32).collect();
        order.sort_unstable_by(|&a, &b| strength(b).total_cmp(&strength(a)).then(a.cmp(&b)));
        let links = network.graph.links();
        let draw_links = order.iter().map(|&id| links[id as usize]).collect();

        let mut landmarks: Vec<u32> = nodes.collect();
        // Without links, no node stands out.
        landmarks.retain(|&n| network.degree(n) > 0);
        let unlinked = network.names.len() - landmarks.len();
        landmarks.sort_by_key(|&n| std::cmp::Reverse(network.degree(n)));
        landmarks.truncate(LANDMARKS);
        Self {
            radii,
            draw_links,
            landmarks,
            unlinked,
        }
    }
}

/// A network with everything needed to show it.
pub struct Dataset {
    /// Shared with background threads, which only read it.
    // Rust: `Arc` is a counted reference that can cross threads. Cloning it
    // copies the pointer, not the network.
    pub network: Arc<Network>,
    /// What to call it.
    pub title: String,
    /// The project file it's saved in, if any.
    pub saved_at: Option<PathBuf>,
    /// Parts of the file that couldn't be read.
    pub problems: Problems,
    /// How it was being looked at when it was saved.
    pub view: BTreeMap<String, String>,
    /// The table it's from and how its rows were read, if it's from one.
    pub table: Option<(PathBuf, Rows)>,
    /// The tables that its file has, if that can have several.
    pub tables: Option<Tables>,
    /// The file it's from, if that's in a Git repository.
    pub in_git: Option<PathBuf>,
    /// The links that its file has, whether or not they're shown.
    pub own: Arc<Own>,
    /// The same for a network with versions.
    pub own_versions: Arc<Vec<LinkSpan>>,
    /// Which links are from which tool. Those with a direction come first.
    pub parts: Vec<LinkPart>,
    /// The same for all links of all versions, if there are some.
    pub(super) part_spans: Vec<std::ops::Range<usize>>,
    /// What the node graph does to the picture.
    pub effect: Effect,
    /// Its versions, if there are several.
    pub versions: Option<Versions>,
    /// What's known about a repository's files, if that's what the nodes are.
    pub files: Option<FileInfo>,
    /// Whether each node isn't in the version being looked at.
    pub absent: Vec<bool>,
    /// What each column holds.
    pub summaries: Vec<Summary>,
    /// What the nodes' names are called, such as "id". There's a column of that name with
    /// them in it, so that everything that goes by a column can go by them too.
    pub names_are: String,
    /// The details nodes can have in common.
    pub fields: Vec<Field>,
    /// The columns with latitude and longitude, if any.
    pub coordinates: Option<(usize, usize)>,
    /// The columns with longitude and latitude that someone chose for a globe instead.
    pub globe: Option<[String; 2]>,
    /// The communities that were found, if any.
    pub groups: Option<Groups>,
    /// The key nodes that were found, if any.
    pub keys: Option<KeyNodes>,
    /// What's worth keeping, with notes.
    pub pins: Pins,
    /// The numbers and times that tools read out of text.
    pub extracted: Extracted,
    /// It's from an earlier session, and something in it isn't saved yet.
    pub rescued: bool,
    /// It was open already, and only read once more.
    pub is_again: bool,
    /// What doesn't fit, if that was looked for.
    pub oddities: Option<Oddities>,
    /// The dependency layers that were found, if any.
    pub layering: Option<Layering>,
    /// What decided the nodes' places.
    pub arrangement: Arrangement,
    /// What decides x, y and z, used when arranged along axes.
    pub along: [Along; 3],
    /// The columns along x, y and z. `None` where it isn't a column.
    pub lanes: [Option<Lane>; 3],
    /// The lowest x, y and z of any node.
    lowest: Vec3,
    /// Pull apart nodes that would share a spot on the axes.
    pub spread: bool,
    /// How far everything is stretched.
    pub scale: Scale,
    /// Whether each node has nothing to place it by.
    pub missing: Vec<bool>,
    /// Leave out nodes without links, unless no node has any.
    hide_unlinked: bool,
    /// How many nodes have no links.
    pub unlinked: usize,
    /// Whether each node is left out of the picture, for either reason.
    pub hidden: Vec<bool>,
    /// Whether the nodes still need proper places.
    pub needs_layout: bool,
    /// Where nodes are drawn. Hidden ones are in the middle.
    pub positions: Vec<[f32; 4]>,
    /// The nodes' own places, for when hidden ones show again. Without the scale.
    pub places: Vec<[f32; 4]>,
    /// What decides the nodes' sizes, each on some of them. Later ones go over earlier ones.
    pub sizes: Vec<(SizeBy, Vec<bool>)>,
    /// The sizes and the largest nodes going by links.
    by_links: (Vec<f32>, Vec<u32>),
    /// Each node's size.
    pub radii: Vec<f32>,
    /// Links strongest first, so drawing only the first ones keeps those.
    pub draw_links: Vec<[u32; 2]>,
    /// The largest nodes, largest first.
    pub landmarks: Vec<u32>,
    /// The nodes' average place, and a radius around it that holds nearly all.
    pub center: Vec3,
    pub radius: f32,
}

impl Dataset {
    /// Read or make the network. Can take a while, so not for the UI thread.
    pub fn load(source: &Source) -> Result<Self, String> {
        match source {
            Source::Sample(sample) => Self::sample(sample),
            Source::SolarSystem => Self::solar_system(),
            Source::GlobalTrade => Self::global_trade(),
            Source::Generate(planted) => {
                let made = planted.generate()?;
                let positions = made.positions.clone();
                let mut dataset = Self::new("Random Network".into(), made.into(), positions);
                dataset.add_names("name");
                dataset.link_by_tools();
                Ok(dataset)
            }
            Source::File(path) if path.extension().is_some_and(|e| e == PROJECT) => {
                let Project {
                    network,
                    positions,
                    view,
                    history,
                    repository,
                } = da_io::project::open(path)?;
                let mut dataset = Self::new(title_of(path), network, positions);
                dataset.set_undirected(view.get(UNDIRECTED).is_some_and(|v| v == "true"));
                if let Some(history) = history {
                    let now = view.get("version").and_then(|v| v.parse().ok());
                    dataset.set_versions(history, now);
                }
                if let Some(repository) = repository {
                    dataset.set_files(repository);
                    if let Some(files) = &mut dataset.files {
                        files.set_source(sources::recall(path));
                    }
                }
                dataset.saved_at = Some(path.clone());
                dataset.view = older::view(view);
                dataset.restore();
                Ok(dataset)
            }
            Source::File(path) if path.is_dir() => Self::folder(path),
            Source::Repository(path) => Self::folder(path),
            Source::Again(again) => Self::again(again),
            Source::File(path) => Self::import(path, &TableChoice::default()),
            Source::Table(path, choice) => Self::import(path, choice),
            Source::Versions(paths) => {
                let title = match paths.first() {
                    Some(path) => format!("{} and others", title_of(path)),
                    None => return Err("there are no files".into()),
                };
                Self::with_history(title, da_io::versions::from_files(paths)?, None)
            }
            Source::Git(path, choice) => {
                let import = da_io::versions::from_git(path, choice.clone())?;
                let mut dataset = Self::with_history(title_of(path), import, None)?;
                // It's the Git tool that says what was read.
                dataset.in_git = Some(path.clone());
                Ok(dataset)
            }
            Source::Kept(path, is_unsaved) => {
                let mut dataset = Self::load(&Source::File(path.clone()))?;
                // As if it had never been closed.
                dataset.saved_at = dataset.view.get(rescue::FROM).map(PathBuf::from);
                if let Some(title) = dataset.view.get(rescue::TITLE) {
                    dataset.title.clone_from(title);
                }
                if let Some(files) = &mut dataset.files {
                    files.set_source(dataset.view.get(rescue::FILES).map(PathBuf::from));
                }
                dataset.in_git = dataset.view.get(rescue::IN_GIT).map(PathBuf::from);
                dataset.rescued = *is_unsaved;
                if let Some(project) = dataset.saved_at.as_ref().filter(|_| !is_unsaved) {
                    if rescue::is_newer(project, path) {
                        // Changed since, by another window or on another computer.
                        return Self::load(&Source::File(project.clone()));
                    }
                    // If it's gone, this is all there is.
                    dataset.rescued = !project.exists();
                }
                Ok(dataset)
            }
        }
    }

    /// Bring back how things were being looked at, as `view` says.
    fn restore(&mut self) {
        let view = std::mem::take(&mut self.view);
        self.add_names(view.get(NAMES_ARE).map_or("name", String::as_str));
        self.set_hide_unlinked(view.get("hide unlinked").is_some_and(|v| v == "true"));
        self.extracted = values::restore(self, &view);
        self.restore_point_columns();
        // Everything after this can go by the links.
        self.scale = Scale::read(&view).unwrap_or_default();
        self.globe = globe_in(&view);
        self.spread = view.get("spread").is_none_or(|v| v != "false");
        self.view = view;
        self.link_by_tools();
        let view = std::mem::take(&mut self.view);
        match view.get("arrangement").map(String::as_str) {
            // The file doesn't say who's hidden, but the columns do.
            Some("globe") => {
                // It can be that nobody chose the columns yet.
                if !self.place_on_globe() {
                    self.arrangement = Arrangement::Globe;
                }
            }
            Some("axes") => {
                let along = ["axis x", "axis y", "axis z"].map(|name| {
                    let text = view.get(name).map_or("flat", String::as_str);
                    self.read_along(text)
                });
                let places = self.places.clone();
                self.place_on_axes(along, places);
            }
            Some("folders") if self.files.is_some() => self.place_in_folders(),
            Some("orbits") => {
                self.place_on_orbits();
            }
            other => {
                match other {
                    Some("scattered") => self.arrangement = Arrangement::Scattered,
                    Some("random") => self.arrangement = Arrangement::Random,
                    _ => {}
                }
                // Measured again, without the hidden ones.
                self.move_to(self.places.clone());
            }
        }
        self.groups = Groups::restore(&self.network, &self.summaries, &view);
        self.keys = KeyNodes::restore(&self.network, &view);
        self.pins = Pins::restore(&self.network, self.folders(), &view);
        self.oddities = Oddities::restore(&self.network, &view);
        self.layering = Layering::restore(&self.network, self.directed_links(), &view);
        if let Some(base) = view.get("compare with").and_then(|v| v.parse().ok()) {
            self.compare_with(Some(base));
        }
        self.view = view;
    }

    /// Read a folder that was open before, and look at it the same way.
    fn again(again: &Again) -> Result<Self, String> {
        let mut dataset = Self::repository(&again.folder, again.with_history)?;
        dataset.view.clone_from(&again.view);
        // These are about files by their number, versions, or where files were.
        for name in ["selected nodes", "version", "compare with", "camera"] {
            dataset.view.remove(name);
        }
        dataset.restore();
        match again.view.get("arrangement").map(String::as_str) {
            Some("links") if !dataset.network_for_places().graph.links().is_empty() => {
                dataset.arrangement = Arrangement::Links;
                dataset.needs_layout = true;
            }
            Some("links" | "scattered") => dataset.scatter(),
            Some("random") => dataset.place_at_random(),
            _ => {}
        }
        dataset.title.clone_from(&again.title);
        dataset.saved_at.clone_from(&again.saved_at);
        dataset.rescued = again.rescued;
        dataset.is_again = true;
        Ok(dataset)
    }

    /// Made-up rows. Three of their numbers decide where they are, and a tool says so.
    fn sample(sample: &Sample) -> Result<Self, String> {
        let network = sample.generate()?;
        let positions = vec![[0.0; 4]; network.names.len()];
        let mut dataset = Self::new("Sample".into(), network, positions);
        dataset.add_names("id");
        let along = ["float1", "float2", "float3"]
            .map(|name| dataset.read_along(&format!("column||even|{name}")));
        dataset.place_on_axes(along, dataset.places.clone());
        dataset.view = as_view(&tools_with_axes());
        dataset.view.insert("color by".into(), "string1".into());
        Ok(dataset)
    }

    /// The Sun and what goes around it. Every body is linked to what it orbits.
    fn solar_system() -> Result<Self, String> {
        let da_io::Import {
            network, names_are, ..
        } = da_io::read_rows(SOLAR_SYSTEM, b',')?;
        let positions = vec![[0.0; 4]; network.names.len()];
        let mut dataset = Self::new("Solar System".into(), network, positions);
        dataset.add_names(names_are.as_deref().unwrap_or("name"));
        // The tool that makes the links, right after the start.
        let mut filter = Filter::usual();
        filter.insert_first(Step::Link(Linker::PointsTo(PointsTo {
            from: "orbits".into(),
            to: String::new(),
        })));
        dataset.view = as_view(&filter);
        dataset.link_by_tools();
        dataset.place_on_orbits();
        // Lines from the Sun to every asteroid would hide everything else. Links are as
        // strong as each other, so the file's first ones are kept: planets and moons.
        let is_small = |group: &str| {
            let large = ["star", "planet", "dwarf planet", "moon"];
            !large.contains(&group)
        };
        let kind = dataset.network.columns.iter().find(|c| c.name == "kind");
        if let Some(Values::Text(kinds)) = kind.map(|c| &c.values) {
            let large = kinds.iter().take_while(|kind| !is_small(kind)).count();
            let percent = 100.0 * (large - 1) as f64 / dataset.draw_links.len() as f64;
            // The slider has one decimal, and would count as changed otherwise.
            let percent = (percent * 10.0).ceil() / 10.0;
            let name = "links percent".to_string();
            dataset.view.insert(name, percent.to_string());
        }
        Ok(dataset)
    }

    /// Trade routes and what they join: places, goods, powers, companies and events.
    fn global_trade() -> Result<Self, String> {
        let import = da_io::graph_json::read(GLOBAL_TRADE)?;
        let positions = vec![[0.0; 4]; import.network.names.len()];
        let mut dataset = Self::new("Global Trade".into(), import.network, positions);
        dataset.add_names("name");
        dataset.set_undirected(!import.is_directed);
        let mut filter = Filter::usual();
        filter.insert_first(Step::Timeline);
        filter.insert_first(Step::Link(Linker::File));
        dataset.view = as_view(&filter);
        dataset.view.insert("color by".into(), "kind".into());
        // Ready to play, from the first routes to today.
        dataset.view.insert("time".into(), "start".into());
        dataset.link_by_tools();
        dataset.place_on_globe();
        Ok(dataset)
    }

    /// Import a file and find places for its nodes.
    fn import(path: &Path, choice: &TableChoice) -> Result<Self, String> {
        let import = da_io::import(path, choice)?;
        let (count, links) = (
            import.network.names.len(),
            import.network.graph.links().len(),
        );
        let positions = vec![[0.0; 4]; count];
        let mut dataset = Self {
            problems: import.problems,
            in_git: is_in_git(path).then(|| path.to_path_buf()),
            table: import.rows.map(|rows| (path.to_path_buf(), rows)),
            tables: import.tables,
            ..Self::new(title_of(path), import.network, positions)
        };
        dataset.add_names(import.names_are.as_deref().unwrap_or("name"));
        dataset.set_undirected(!import.is_directed);
        dataset.link_by_tools();
        let is_placed = dataset.place_on_globe();
        dataset.needs_layout = !is_placed && links > 0;
        if !is_placed && links == 0 {
            dataset.scatter();
        }
        Ok(dataset)
    }

    /// How its table was read, so that the same can be done again.
    pub fn table_choice(&self) -> TableChoice {
        let name = |t: &Tables| t.names.get(t.chosen).cloned();
        TableChoice {
            rows: self.table.as_ref().map(|(_, rows)| *rows),
            name: self.tables.as_ref().and_then(name),
        }
    }

    /// Read the files in a folder. A tool can ask for their history, which is only read right
    /// away if there's nothing else.
    fn folder(path: &Path) -> Result<Self, String> {
        let is_bare = da_repo::control(path).is_some_and(|c| c.is_bare);
        Self::repository(path, is_bare)
    }

    /// Read the files in a folder, or their history, and place them by their folders.
    fn repository(path: &Path, with_history: bool) -> Result<Self, String> {
        let found = da_repo::read(path, with_history)?;
        let problems = Problems {
            count: found.notes.len(),
            messages: found.notes,
        };
        let history = found.history;
        let import = HistoryImport {
            history,
            problems,
            is_directed: true,
            names_are: None,
        };
        let path = std::path::absolute(path).unwrap_or(path.to_path_buf());
        let mut dataset = Self::with_history(title_of(&path), import, Some(found.repository))?;
        if let Some(files) = &mut dataset.files {
            files.set_source(Some(path));
        }
        dataset.place_in_folders();
        dataset.needs_layout = false;
        Ok(dataset)
    }

    fn set_files(&mut self, repository: Repository) {
        let mut files = FileInfo::new(repository, &self.network.names);
        files.count(&self.absent);
        self.files = Some(files);
    }

    /// Put files with others from the same folder.
    pub fn place_in_folders(&mut self) {
        let Some(files) = &mut self.files else { return };
        let (folders, places) = folders::arrange(&self.network.names);
        files.folders = folders;
        self.arrangement = Arrangement::Folders;
        self.set_missing(vec![false; places.len()]);
        self.move_to(places);
    }

    /// Every folder of a repository, however its files are arranged.
    pub fn folders(&self) -> &[Folder] {
        self.files.as_ref().map_or(&[], |f| &f.folders)
    }

    /// Where a folder's ball is and how large, if files are arranged that way.
    pub fn ball(&self, folder: usize) -> Option<(Vec3, f32)> {
        let folder = self.shown_folders().get(folder)?;
        let stretch = self.stretch();
        Some((
            Vec3::from(folder.center) * stretch,
            folder.radius * stretch.max_element(),
        ))
    }

    /// The folders with their places, if that's how files are arranged.
    pub fn shown_folders(&self) -> &[Folder] {
        match &self.files {
            Some(files) if self.arrangement == Arrangement::Folders => &files.folders,
            _ => &[],
        }
    }

    /// Show the latest version of a network, and find places for its nodes.
    fn with_history(
        title: String,
        import: HistoryImport,
        repository: Option<Repository>,
    ) -> Result<Self, String> {
        let HistoryImport {
            history,
            problems,
            is_directed,
            names_are,
        } = import;
        let network = history.at(history.versions.len() - 1);
        let positions = vec![[0.0; 4]; network.names.len()];
        let mut dataset = Self::new(title, network, positions);
        dataset.problems = problems;
        dataset.set_undirected(!is_directed);
        dataset.set_versions(history, None);
        dataset.add_names(names_are.as_deref().unwrap_or("name"));
        // Before the links, since files get other tools for those.
        if let Some(repository) = repository {
            dataset.set_files(repository);
        }
        dataset.link_by_tools();
        let has_links = !dataset.network_for_places().graph.links().is_empty();
        let is_placed = dataset.place_on_globe();
        dataset.needs_layout = !is_placed && has_links;
        if !is_placed && !has_links {
            dataset.scatter();
        }
        Ok(dataset)
    }

    /// Say which versions the network has, and which one it is now: the latest if
    /// that's unknown.
    fn set_versions(&mut self, history: History, now: Option<usize>) {
        self.own_versions = Arc::new(history.links.clone());
        let own = own_part(0..history.links.len());
        let mut versions = Versions::new(history);
        versions.now = now.unwrap_or(versions.now).min(versions.now);
        self.absent = versions.history.present(versions.now);
        self.absent.iter_mut().for_each(|there| *there = !*there);
        // What a column is good for shouldn't change with every version, so go by
        // all of them. Columns from analyses aren't in the history.
        let whole = &versions.whole;
        for (summary, column) in self.summaries.iter_mut().zip(&whole.columns) {
            *summary = column.values.summary();
        }
        self.fields = alike::fields(&self.network, &self.summaries);
        self.coordinates = whole.coordinates();
        self.versions = Some(versions);
        self.set_parts(vec![own]);
        self.count_unlinked();
        self.update_hidden();
        self.move_to(self.places.clone());
    }

    /// Look at another version. Nodes keep their places, unless an axis says
    /// otherwise.
    pub fn go_to_version(&mut self, version: usize) {
        let Some(versions) = &mut self.versions else {
            return;
        };
        versions.now = version;
        let base = versions.compared.as_ref().map(|c| c.base);
        self.show_version(base);
        if let Some(layering) = &mut self.layering {
            layering.outdated = true;
        }
    }

    /// Compare with another version, or stop comparing. What was found stays valid,
    /// since it's still the same version that's being looked at.
    pub fn compare_with(&mut self, base: Option<usize>) {
        let Some(versions) = &self.versions else {
            return;
        };
        let base = base.map(|b| b.min(versions.count() - 1));
        let groups = self.groups.as_ref().map(|g| g.outdated);
        let keys = self.keys.as_ref().map(|k| k.outdated);
        let odd = self.oddities.as_ref().map(|o| o.outdated);
        self.show_version(base);
        if let (Some(g), Some(was)) = (&mut self.groups, groups) {
            g.outdated = was;
        }
        if let (Some(k), Some(was)) = (&mut self.keys, keys) {
            k.outdated = was;
        }
        if let (Some(o), Some(was)) = (&mut self.oddities, odd) {
            o.outdated = was;
        }
    }

    /// The comparison with another version, if there is one.
    pub fn compared(&self) -> Option<&Compared> {
        self.versions.as_ref()?.compared.as_ref()
    }

    /// The links to draw, strongest first. When comparing, those that only the other
    /// version has come last.
    pub fn links_to_draw(&self) -> Cow<'_, [[u32; 2]]> {
        // Rust: `Cow` is either borrowed or owned, so nothing is copied without need.
        match self.compared() {
            Some(c) if !c.ghost_links.is_empty() => {
                [&self.draw_links[..], &c.ghost_links].concat().into()
            }
            _ => (&self.draw_links).into(),
        }
    }

    /// Get everything ready to show the current version, compared with `base` if
    /// there is one.
    pub(super) fn show_version(&mut self, base: Option<usize>) {
        let Some(versions) = &mut self.versions else {
            return;
        };
        let version = versions.now;
        let history = &versions.history;
        let compared = base.map(|base| Compared::new(history, version, base));
        let mut network = history.at(version);
        if let Some(c) = &compared {
            // Ghosts have no links, but show what they were.
            let ghosts = c.ghosts.iter().zip(0u32..).filter(|(is, _)| **is);
            let ghosts: Vec<u32> = ghosts.map(|(_, n)| n).collect();
            let columns = network.columns.iter_mut().zip(&c.other(version).columns);
            for (column, other) in columns {
                column.values.copy_from(&other.values, &ghosts);
            }
        }
        // What analyses added isn't in the history.
        let added = self.network.columns.iter().skip(history.columns.len());
        network.columns.extend(added.cloned());
        self.absent = history.present(version);
        self.absent.iter_mut().for_each(|there| *there = !*there);
        let mut looks = Looks::new(&network);
        if let Some(c) = &compared {
            for (n, _) in c.ghosts.iter().enumerate().filter(|(_, is)| **is) {
                looks.radii[n] = radius(c.other(version), n as u32);
            }
        }
        versions.compared = compared;
        self.relink(network, looks);
        self.count_parts();
        self.count_unlinked();
        match self.arrangement {
            Arrangement::Globe => {
                self.place_on_globe();
            }
            Arrangement::Axes => self.place_on_axes(self.along, self.places.clone()),
            Arrangement::Orbits => {
                self.place_on_orbits();
            }
            Arrangement::Links
            | Arrangement::Scattered
            | Arrangement::Random
            | Arrangement::Folders => {}
        }
        if let Some(files) = &mut self.files {
            files.count(&self.absent);
        }
    }

    /// Its versions, if there are several to go through. A plain folder has only the
    /// present.
    pub fn several_versions(&self) -> Option<&Versions> {
        self.versions.as_ref().filter(|v| v.count() > 1)
    }

    /// The network that decides where nodes go: all versions at once, so that nodes
    /// stay put from one to the next.
    pub fn network_for_places(&self) -> Arc<Network> {
        let versions = self.versions.as_ref();
        versions.map_or(&self.network, |v| &v.whole).clone()
    }

    /// The colors that a tool asks for. `None` if it leaves them alone, or goes by something
    /// that isn't there.
    pub fn coloring_by(&self, look: &Appearance) -> Option<Coloring> {
        match &look.color {
            ColorBy::Same => None,
            ColorBy::Nothing => Some(Coloring::new(&self.network, None)),
            ColorBy::Change => self.compared().map(Coloring::by_change),
            ColorBy::Custom(color) => Some(Coloring::plain(&self.network, *color)),
            ColorBy::Column(name) => {
                let mut columns = self.network.columns.iter();
                let column = columns.position(|c| c.name == *name)?;
                let kind = &self.network.columns[column].values;
                if !matches!(kind, Values::Text(_)) {
                    return Some(self.coloring_by_numbers(column, &look.gradient));
                }
                let mut coloring = self.coloring(Some(column));
                if let Some(chosen) = look.chosen.get(name) {
                    coloring.choose(chosen);
                }
                Some(coloring)
            }
            ColorBy::Links => {
                let nodes = 0..self.network.graph.node_count();
                let links = nodes.map(|n| Some(self.network.degree(n) as f64));
                let links: Vec<_> = links.collect();
                let range = range(&links, NOTHING);
                let gradient = &look.gradient;
                Some(Coloring::by_numbers(None, &links, range, false, gradient))
            }
        }
    }

    /// Colors by a column of numbers or dates. With versions they stand for the same in
    /// each.
    fn coloring_by_numbers(&self, column: usize, gradient: &Gradient) -> Coloring {
        let numbers = |network: &Network| self.numbers(&network.columns[column].values, column);
        let now = numbers(&self.network);
        let mut ends = range(&now, NOTHING);
        if let Some(v) = &self.versions
            && column < v.whole.columns.len()
        {
            ends = range(&numbers(&v.whole), ends);
        }
        let is_time = matches!(self.network.columns[column].values, Values::Time(_));
        Coloring::by_numbers(Some(column), &now, ends, is_time, gradient)
    }

    /// The numbers in a column, with dates in seconds. Coordinates only if they're real:
    /// typos like a latitude of 5,000 would squash the rest.
    fn numbers(&self, values: &Values, column: usize) -> Vec<Option<f64>> {
        let numbers = match values {
            Values::Number(numbers) => numbers,
            Values::Time(times) => return times.iter().map(|t| t.map(|t| t as f64)).collect(),
            Values::Text(_) => return vec![None; self.network.names.len()],
        };
        match self.coordinates {
            Some((lat, _)) if lat == column => {
                let real = numbers.iter().map(|d| d.filter(|d| d.abs() <= 90.0));
                real.collect()
            }
            Some((_, lon)) if lon == column => place::for_map(numbers),
            _ => numbers
                .iter()
                .map(|n| n.filter(|n| n.is_finite()))
                .collect(),
        }
    }

    /// Colors by a column. With versions they stand for the same in each, as far as
    /// the column isn't from an analysis.
    pub fn coloring(&self, column: Option<usize>) -> Coloring {
        let mut network = &self.network;
        if let (Some(v), Some(c)) = (&self.versions, column)
            && c < v.whole.columns.len()
        {
            network = &v.whole;
        }
        let mut coloring = Coloring::new(network, column);
        coloring.follow(&self.network);
        coloring
    }

    /// How many nodes there are, not counting those that other versions have.
    pub fn node_count(&self) -> usize {
        self.absent.iter().filter(|absent| !**absent).count()
    }

    /// Nodes that aren't there have no links either, but that's another matter.
    fn count_unlinked(&mut self) {
        self.unlinked -= self.absent.len() - self.node_count();
    }

    /// Make a network ready to show, with its nodes at `positions`.
    pub fn new(title: String, network: Network, positions: Vec<[f32; 4]>) -> Self {
        let looks = Looks::new(&network);

        let summaries = network.summaries();
        let mut dataset = Self {
            title,
            saved_at: None,
            problems: Problems::default(),
            view: BTreeMap::new(),
            table: None,
            tables: None,
            in_git: None,
            parts: match network.graph.links().len() {
                0 => Vec::new(),
                count => vec![own_part(0..count)],
            },
            part_spans: Vec::new(),
            own: Arc::new(Own {
                links: network.graph.links().to_vec(),
                strength: network.strength.clone(),
                undirected: false,
            }),
            own_versions: Arc::default(),
            versions: None,
            files: None,
            absent: vec![false; network.names.len()],
            effect: Effect::default(),
            fields: alike::fields(&network, &summaries),
            summaries,
            names_are: String::new(),
            coordinates: network.coordinates(),
            globe: None,
            arrangement: Arrangement::Links,
            groups: None,
            keys: None,
            layering: None,
            oddities: None,
            pins: Pins::default(),
            extracted: Extracted::new(),
            rescued: false,
            is_again: false,
            along: if looks.draw_links.is_empty() {
                [Along::Flat; 3]
            } else {
                [Along::Links; 3]
            },
            lanes: [None, None, None],
            spread: true,
            scale: Scale::default(),
            missing: vec![false; network.names.len()],
            hide_unlinked: false,
            unlinked: looks.unlinked,
            hidden: vec![false; network.names.len()],
            needs_layout: false,
            positions: Vec::new(),
            places: Vec::new(),
            sizes: Vec::new(),
            by_links: (looks.radii.clone(), looks.landmarks.clone()),
            radii: looks.radii,
            draw_links: looks.draw_links,
            landmarks: looks.landmarks,
            lowest: Vec3::ZERO,
            center: Vec3::ZERO,
            radius: 1.0,
            network: Arc::new(network),
        };
        dataset.move_to(positions);
        dataset
    }

    /// Have a column with the names, called `title` unless there's another of that name.
    /// Projects have one already, except older ones.
    fn add_names(&mut self, title: &str) {
        let names = as_values(&self.network.names);
        let mut columns = self.network.columns.iter();
        if let Some(column) = columns.find(|c| c.values == names) {
            self.names_are.clone_from(&column.name);
            return;
        }
        let is_free = |name: &&str| self.network.columns.iter().all(|c| c.name != **name);
        // Something else in the data may be called that, such as a "name" beside an "id".
        let title = [title, "id", "node"].into_iter().find(is_free);
        let title = title.unwrap_or("node name");
        self.summaries.push(names.summary());
        let network = Arc::make_mut(&mut self.network);
        let [place] = columns::put(network, None, [title], [names]);
        self.names_are.clone_from(&network.columns[place].name);
        self.fields = alike::fields(&self.network, &self.summaries);
    }

    /// Every column with its place, in the order that lists to choose from have them.
    pub fn listed(&self) -> impl Iterator<Item = (usize, &Column)> {
        let mut all: Vec<_> = self.network.columns.iter().enumerate().collect();
        all.sort_by(|(_, a), (_, b)| alphabetical(&a.name, &b.name));
        all.into_iter()
    }

    /// The columns that say something about a node besides its name.
    pub fn about(&self) -> impl Iterator<Item = &Column> {
        let columns = self.network.columns.iter();
        columns.filter(|c| c.name != self.names_are)
    }

    /// Give the same nodes other links. They stay where they are.
    pub(super) fn relink(&mut self, network: Network, looks: Looks) {
        self.network = Arc::new(network);
        self.by_links = (looks.radii, looks.landmarks);
        self.draw_links = looks.draw_links;
        self.unlinked = looks.unlinked;
        if let Some(groups) = &mut self.groups {
            groups.outdated = true;
        }
        if let Some(keys) = &mut self.keys {
            keys.outdated = true;
        }
        if let Some(odd) = &mut self.oddities {
            odd.outdated = true;
        }
        self.resize();
        self.update_hidden();
        // The center depends on who's shown.
        self.move_to(self.places.clone());
    }

    /// Give the nodes the sizes that `sizes` says.
    pub fn resize(&mut self) {
        (self.radii, self.landmarks) = self.by_links.clone();
        let mut has_columns = false;
        for (by, within) in &self.sizes {
            let sizes = match by {
                SizeBy::Same => continue,
                SizeBy::Links => self.by_links.0.clone(),
                SizeBy::Custom(size) => {
                    let size = if size.is_finite() { *size } else { 1.0 };
                    vec![ALONE * size.clamp(LEAST_SIZE, MOST_SIZE); within.len()]
                }
                SizeBy::Column(name) => match self.sizes_by(name) {
                    Some(sizes) => {
                        has_columns = true;
                        sizes
                    }
                    None => continue,
                },
            };
            let all = self.radii.iter_mut().zip(sizes).zip(within);
            all.filter(|(_, is_in)| **is_in)
                .for_each(|((radius, size), _)| *radius = size);
        }
        if has_columns {
            // The largest get their names shown first.
            let mut order: Vec<u32> = (0..self.radii.len() as u32).collect();
            let radius = |n: u32| self.radii[n as usize];
            order.sort_by(|&a, &b| radius(b).total_cmp(&radius(a)));
            order.truncate(LANDMARKS);
            self.landmarks = order;
        }
    }

    /// How large each node is by a column of numbers, if it has any above 0.
    fn sizes_by(&self, column: &str) -> Option<Vec<f32>> {
        let column = self.network.columns.iter().find(|c| c.name == column)?;
        let Values::Number(values) = &column.values else {
            return None;
        };
        let most = values.iter().flatten().copied().fold(0.0, f64::max);
        if most <= 0.0 {
            return None;
        }
        // The largest is as large as it would be otherwise. Unknown values and
        // those below 0 are smallest.
        let least = 0.12;
        let range = self.by_links.0.iter().copied().fold(1.0, f32::max) - least;
        let size = |v: &Option<f64>| (v.unwrap_or(0.0).max(0.0) / most).sqrt() as f32;
        Some(values.iter().map(|v| least + range * size(v)).collect())
    }

    /// Scatter the nodes at random, for lack of anything better.
    pub fn scatter(&mut self) {
        self.place_at_random();
        self.arrangement = Arrangement::Scattered;
    }

    /// Scatter the nodes at random because someone wants that.
    pub fn place_at_random(&mut self) {
        self.arrangement = Arrangement::Random;
        self.along = [Along::Flat; 3];
        self.set_missing(vec![false; self.positions.len()]);
        self.move_to(place::in_ball(self.positions.len(), 1, self.spread));
    }

    /// The columns with latitude and longitude that a globe goes by: those someone chose, if
    /// they're there.
    pub fn globe_columns(&self) -> Option<(usize, usize)> {
        let chosen = self.globe.as_ref().and_then(|g| self.numbers_named(g));
        chosen.map(|[lon, lat]| (lat, lon)).or(self.coordinates)
    }

    /// What those are called, longitude first.
    pub fn globe_names(&self) -> Option<[String; 2]> {
        let name = |column: usize| self.network.columns[column].name.clone();
        self.globe_columns()
            .map(|(lat, lon)| [name(lon), name(lat)])
    }

    /// Columns to begin with on a globe, longitude first, if it's not known which are right.
    /// The x and y that a tool read from text come first, then any that could be degrees.
    pub fn globe_guess(&self) -> Option<[String; 2]> {
        let fits = |name: &String, most: f64| {
            let column = self.network.columns.iter().find(|c| c.name == *name);
            column.is_some_and(|c| match &c.values {
                Values::Number(all) => all.iter().flatten().all(|n| n.abs() <= most),
                _ => false,
            })
        };
        let is_pair = |x: &String, y: &String| fits(x, 180.0) && fits(y, 90.0);
        let made = self.extracted.values().find_map(|made| match &made[..] {
            [x, y, ..] if x.ends_with(" x") && is_pair(x, y) => Some([x.clone(), y.clone()]),
            _ => None,
        });
        if made.is_some() {
            return made;
        }
        let numbers = self.network.columns.iter();
        let numbers = numbers.filter(|c| matches!(c.values, Values::Number(_)));
        let names: Vec<String> = numbers.map(|c| c.name.clone()).collect();
        let all = || names.iter().filter(|name| fits(name, 90.0)).chain(&names);
        let first = all().next()?;
        // With a single one, it has to do for both.
        let second = all().find(|name| *name != first).unwrap_or(first);
        Some([first.clone(), second.clone()])
    }

    /// The columns with these names, if both are there and have numbers.
    pub fn numbers_named(&self, names: &[String; 2]) -> Option<[usize; 2]> {
        let columns = &self.network.columns;
        let find = |name: &String| {
            let is_it = |c: &Column| c.name == *name && matches!(c.values, Values::Number(_));
            columns.iter().position(is_it)
        };
        let [a, b] = names;
        Some([find(a)?, find(b)?])
    }

    /// Put the nodes on a globe by their coordinates, hiding any without.
    /// Returns whether there are coordinates to go by.
    pub fn place_on_globe(&mut self) -> bool {
        let Some((lat, lon)) = self.globe_columns() else {
            return false;
        };
        let columns = &self.network.columns;
        let (Values::Number(lat), Values::Number(lon)) =
            (&columns[lat].values, &columns[lon].values)
        else {
            return false;
        };
        let places = place::on_globe(lat, lon, self.spread);
        self.arrangement = Arrangement::Globe;
        self.set_missing(places.missing);
        self.move_to(places.at);
        true
    }

    /// If a tool read places on Earth from text, use those again. Files don't say which
    /// columns they are.
    fn restore_point_columns(&mut self) {
        if self.coordinates.is_some() {
            return;
        }
        let place = |name: &String| self.network.columns.iter().position(|c| c.name == *name);
        let found = self.extracted.iter().find_map(|((_, from), made)| {
            let Values::Text(texts) = &self.network.columns[place(from)?].values else {
                return None;
            };
            let [x, y] = &made[..] else { return None };
            extract::has_points(texts).then_some((place(y)?, place(x)?))
        });
        self.coordinates = found;
    }

    /// Whether there are orbits to place the nodes by.
    pub fn has_orbits(&self) -> bool {
        self.directed_links() > 0 && orbits::has_orbits(&self.network)
    }

    /// Put the nodes on their orbits. Returns whether there are any.
    pub fn place_on_orbits(&mut self) -> bool {
        let Some(places) = orbits::around(&self.network, self.directed_links()) else {
            return false;
        };
        self.arrangement = Arrangement::Orbits;
        self.set_missing(places.missing);
        self.move_to(places.at);
        true
    }

    /// Put nodes along x, y and z as `along` says, hiding any without a value for
    /// one of them. Directions that come from links are taken from `places`.
    pub fn place_on_axes(&mut self, along: [Along; 3], places: Vec<[f32; 4]>) {
        let count = self.network.names.len();
        let mut missing = vec![false; count];
        let half = self.half_size();
        let axes = along.map(|a| self.axis(a));
        // Degrees are equally long both ways on a map, or it would look
        // stretched. Toward the poles, a degree of longitude covers less ground.
        let mut halves = [half; 3];
        if let Some((lat, lon)) = self.coordinates {
            let find = |wanted| {
                let is_it = |a: &Along| matches!(a, Along::Column { column, log: false, .. } if *column == wanted);
                let i = along.iter().position(is_it)?;
                Some((i, axes[i].as_ref()?))
            };
            if let (Some((y, lat)), Some((x, lon))) = (find(lat), find(lon)) {
                let (tall, wide) = (lat.span(), lon.span() * lat.middle().to_radians().cos());
                let most = tall.max(wide).max(f64::MIN_POSITIVE);
                halves[y] = half * (tall / most) as f32;
                halves[x] = half * (wide / most) as f32;
            }
        }
        for (i, axis) in axes.into_iter().enumerate() {
            self.lanes[i] = axis.map(|axis| Lane {
                title: self.title_along(along[i]),
                ticks: axis.ticks(),
                origin: axis.origin(),
                at: axis.at,
                half: halves[i],
            });
        }
        for lane in self.lanes.iter().flatten() {
            for (missing, at) in missing.iter_mut().zip(&lane.at) {
                *missing |= at.is_none();
            }
        }
        self.set_missing(missing);
        self.along = along;
        self.arrangement = Arrangement::Axes;
        let places = self.along_axes(places);
        self.move_to(places);
    }

    /// The column along one direction, if it's a column.
    fn axis(&self, along: Along) -> Option<Axis> {
        let Along::Column { column, part, log } = along else {
            return None;
        };
        let values = &self.network.columns[column].values;
        if !matches!(self.coordinates, Some((a, b)) if column == a || column == b) {
            return Some(Axis::new(values, part, log));
        }
        let real = Values::Number(self.numbers(values, column));
        Some(Axis::new(&real, part, log))
    }

    fn title_along(&self, along: Along) -> String {
        match along {
            Along::Flat => "flat".into(),
            Along::Random => "random".into(),
            Along::Links => "links".into(),
            Along::Column { column, part, log } => {
                let name = &self.network.columns[column].name;
                let detail = if log { "log" } else { part.word() };
                if detail.is_empty() {
                    name.clone()
                } else {
                    format!("{name} ({detail})")
                }
            }
        }
    }

    /// Put nodes in line with the axes, keeping `places` only in the directions
    /// that come from links.
    pub fn along_axes(&self, mut places: Vec<[f32; 4]>) -> Vec<[f32; 4]> {
        let half = self.half_size();
        for i in (0..3).filter(|&i| self.along[i] == Along::Random) {
            // Each direction has its own seed, or nodes would end up on a diagonal.
            let line = place::at_random(places.len(), i as u64);
            for (place, at) in places.iter_mut().zip(line) {
                place[i] = at * half;
            }
        }
        for (node, place) in places.iter_mut().enumerate() {
            for i in 0..3 {
                match (&self.lanes[i], self.along[i]) {
                    (Some(lane), _) => place[i] = lane.at[node].map_or(0.0, |at| at * lane.half),
                    (None, Along::Links | Along::Random) => {}
                    (None, _) => place[i] = 0.0,
                }
            }
        }
        // Links already keep nodes apart.
        if !self.spread || self.along.contains(&Along::Links) {
            return places;
        }
        let mut places = Places {
            at: places,
            missing: self.missing.clone(),
        };
        place::spread(&mut places);
        places.at
    }

    /// How far nodes at random go either side of the middle, along x, y or z.
    pub fn random_reach(&self, axis: usize) -> f32 {
        let reach = match self.arrangement {
            Arrangement::Axes => self.half_size(),
            _ => place::ball_radius(self.network.names.len()),
        };
        reach * self.stretch()[axis]
    }

    /// How far axes go either side of the middle: more for more nodes.
    fn half_size(&self) -> f32 {
        (0.35 * (self.network.names.len() as f32).sqrt()).clamp(15.0, 400.0)
    }

    /// How far places are stretched in each direction.
    pub fn stretch(&self) -> Vec3 {
        self.scale.stretch()
    }

    /// Whether a node is on the far side of the globe. There's no ground to hide it.
    pub fn is_behind_globe(&self, node: u32, eye: Vec3) -> bool {
        if self.arrangement != Arrangement::Globe {
            return false;
        }
        // Without the stretching it's round again, and what's in front stays in front.
        let stretch = self.stretch();
        let (place, eye) = (self.place(node) / stretch, eye / stretch);
        place.dot(eye) < place.length_squared()
    }

    /// How far a column's axis goes either side of the middle, as it's drawn.
    pub fn half_along(&self, axis: usize) -> Option<f32> {
        Some(self.lanes[axis].as_ref()?.half * self.stretch()[axis])
    }

    /// The line of a column's axis, as points with `pieces` between them.
    pub fn axis_line(&self, axis: usize, pieces: i32) -> Option<impl Iterator<Item = Vec3>> {
        let half = self.half_along(axis)?;
        let origin = Vec3::from(self.origin());
        Some((0..=pieces).map(move |k| {
            let mut place = origin;
            place[axis] = half * (2.0 * k as f32 / pieces as f32 - 1.0);
            place
        }))
    }

    /// Where the axes meet: at zero, or as near to it as they get.
    pub fn origin(&self) -> [f32; 3] {
        std::array::from_fn(|i| match (&self.lanes[i], self.along[i]) {
            (Some(lane), _) => lane.origin * lane.half * self.stretch()[i],
            (None, Along::Links) => self.lowest[i],
            _ => 0.0,
        })
    }

    /// Whether a column's numbers are so uneven that a log scale shows them best.
    pub fn suits_log(&self, column: usize) -> bool {
        let Values::Number(values) = &self.network.columns[column].values else {
            return false;
        };
        let mut known: Vec<f64> = values.iter().flatten().copied().collect();
        if known.is_empty() || known.iter().any(|v| *v < 0.0) {
            return false;
        }
        let middle = known.len() / 2;
        let (_, &mut median, _) = known.select_nth_unstable_by(middle, f64::total_cmp);
        let most = known.iter().copied().fold(0.0, f64::max);
        median > 0.0 && most > 1_000.0 * median
    }

    /// Write down what decides one direction, for project files.
    pub fn write_along(&self, along: Along) -> String {
        match along {
            Along::Flat => "flat".into(),
            Along::Random => "random".into(),
            Along::Links => "links".into(),
            Along::Column { column, part, log } => {
                let name = &self.network.columns[column].name;
                let scale = if log { "log" } else { "even" };
                format!("column|{}|{scale}|{name}", part.word())
            }
        }
    }

    /// The reverse of [`Self::write_along`]. Anything senseless is flat.
    pub fn read_along(&self, text: &str) -> Along {
        match text {
            "links" => return Along::Links,
            "random" => return Along::Random,
            _ => {}
        }
        let parts: Vec<&str> = text.splitn(4, '|').collect();
        let ["column", part, scale, name] = parts[..] else {
            return Along::Flat;
        };
        let column = self.network.columns.iter().position(|c| c.name == name);
        let part = Part::ALL.into_iter().find(|p| p.word() == part);
        match (column, part) {
            (Some(column), Some(part)) => {
                // Only dates have parts, and only numbers have a log scale.
                let values = &self.network.columns[column].values;
                let is_date = matches!(values, Values::Time(_));
                Along::Column {
                    column,
                    part: if is_date { part } else { Part::Whole },
                    log: scale == "log" && matches!(values, Values::Number(_)),
                }
            }
            _ => Along::Flat,
        }
    }

    /// Say which nodes have nothing to place them by.
    pub fn set_missing(&mut self, missing: Vec<bool>) {
        self.missing = missing;
        self.update_hidden();
    }

    /// Whether nodes without links are left out.
    pub fn hides_unlinked(&self) -> bool {
        self.hide_unlinked && !self.draw_links.is_empty()
    }

    /// Leave out nodes without links, or show them. Everyone needs new places
    /// afterward: hidden nodes don't keep theirs.
    pub fn set_hide_unlinked(&mut self, hide: bool) {
        self.hide_unlinked = hide;
        self.update_hidden();
    }

    fn update_hidden(&mut self) {
        let hides = self.hides_unlinked();
        let network = &self.network;
        let nodes = self.missing.iter().zip(0..);
        let is_absent = |n: u32| self.absent[n as usize];
        let ghosts = self.versions.as_ref().and_then(|v| v.compared.as_ref());
        let is_ghost = |n: u32| ghosts.is_some_and(|c| c.ghosts[n as usize]);
        let is_out = |n: u32| is_absent(n) || (hides && network.degree(n) == 0);
        let is_hidden = |(&missing, n)| missing || (is_out(n) && !is_ghost(n));
        self.hidden = nodes.map(is_hidden).collect();
    }

    /// Whether each node isn't in the version being looked at. Those that are gone
    /// since the version it's compared with still count, because they're drawn.
    pub fn not_drawn(&self) -> Vec<bool> {
        let mut nodes = self.absent.clone();
        let compared = self.versions.as_ref().and_then(|v| v.compared.as_ref());
        if let Some(c) = compared {
            let all = nodes.iter_mut().zip(&c.ghosts);
            all.for_each(|(absent, is_ghost)| *absent &= !is_ghost);
        }
        nodes
    }

    /// How many nodes have nothing to place them by.
    pub fn missing_count(&self) -> usize {
        let nodes = self.missing.iter().zip(&self.absent);
        nodes
            .filter(|(missing, absent)| **missing && !**absent)
            .count()
    }

    /// Give the nodes new places, which are then stretched to the scale. Hidden ones go to
    /// the middle, out of the way of anything that asks where they are.
    pub fn move_to(&mut self, positions: Vec<[f32; 4]>) {
        self.places.clone_from(&positions);
        self.positions = positions;
        let stretch = self.stretch();
        if stretch != Vec3::ONE {
            for place in &mut self.positions {
                for i in 0..3 {
                    place[i] *= stretch[i];
                }
            }
        }
        let at = |p: &[f32; 4]| Vec3::new(p[0], p[1], p[2]);
        let all = self.positions.iter().zip(&self.hidden);
        let shown = all.filter(|(_, hidden)| !**hidden);
        let places: Vec<Vec3> = shown.map(|(place, _)| at(place)).collect();
        let count = places.len();
        self.center = places.iter().sum::<Vec3>() / count.max(1) as f32;
        let lowest = places.iter().copied().reduce(Vec3::min);
        self.lowest = lowest.unwrap_or_default();
        let mut distances: Vec<f32> = places.iter().map(|p| self.center.distance(*p)).collect();
        let middle = self.center.extend(0.0).to_array();
        for (place, _) in self
            .positions
            .iter_mut()
            .zip(&self.hidden)
            .filter(|(_, h)| **h)
        {
            *place = middle;
        }
        self.radius = 1.0;
        if count > 0 {
            let nearly_all = ((count - 1) as f32 * self.nearly_all()) as usize;
            let (_, radius, _) = distances.select_nth_unstable_by(nearly_all, f32::total_cmp);
            self.radius = radius.max(1.0);
        }
    }

    /// The share of nodes that has to be in view when looking at everything. The
    /// farthest few would make the rest look tiny; on a globe that's more, or the
    /// far side would decide.
    pub fn nearly_all(&self) -> f32 {
        match self.arrangement {
            Arrangement::Globe => 0.95,
            // Folders far from the rest are still folders.
            Arrangement::Folders => 1.0,
            _ => 0.999,
        }
    }

    /// Where all nodes are that aren't hidden.
    pub fn shown_places(&self) -> impl Iterator<Item = Vec3> {
        let shown = (0u32..).zip(&self.positions);
        let shown = shown.filter(|(n, _)| self.is_shown(*n));
        shown.map(|(_, [x, y, z, _])| Vec3::new(*x, *y, *z))
    }

    /// Whether a node is shown, whatever the time.
    pub fn is_shown(&self, node: u32) -> bool {
        !self.hidden[node as usize] && self.effect.shows(node)
    }

    /// Both ends of every axis, if there are any.
    pub fn axis_ends(&self) -> Vec<Vec3> {
        if self.arrangement != Arrangement::Axes {
            return Vec::new();
        }
        let origin = self.origin();
        let lanes = (0..3).filter_map(|i| Some((i, self.half_along(i)?)));
        let ends = lanes.flat_map(|(i, half)| {
            [-1.1, 1.1].map(|end| {
                let mut place = origin;
                place[i] = end * half;
                Vec3::from(place)
            })
        });
        ends.collect()
    }

    /// Where a node is, in the three dimensions that are shown.
    pub fn place(&self, node: u32) -> Vec3 {
        let [x, y, z, _] = self.positions[node as usize];
        Vec3::new(x, y, z)
    }

    /// How see-through links should start out: solid enough to see when there
    /// are few, faint enough to see past when there are many.
    pub fn link_opacity(&self) -> f32 {
        let links = self.draw_links.len().max(1) as f32;
        (0.06 * (500_000.0 / links).sqrt()).clamp(0.03, 0.4)
    }
}

#[cfg(test)]
mod tests {
    use da_analysis::linking::Making;

    use super::*;

    #[test]
    fn a_scale_moves_nodes_but_not_their_own_places() {
        let mut d = Dataset::load(&Source::Sample(Sample::default())).unwrap();
        let (positions, places) = (d.positions.clone(), d.places.clone());
        let (origin, ends) = (d.origin(), d.axis_ends());
        d.scale.lock(false);
        d.scale.set(1, 3.0);
        d.move_to(d.places.clone());
        assert_eq!(d.places, places);
        let is_stretched = |(a, b): (&[f32; 4], &[f32; 4])| b[..3] == [a[0], a[1] * 3.0, a[2]];
        assert!(positions.iter().zip(&d.positions).all(is_stretched));
        // The axes go along, and still meet at the same value.
        assert_eq!(d.origin()[1], origin[1] * 3.0);
        let along_y = |ends: &[Vec3]| ends.iter().map(|e| e.y).fold(0.0, f32::max);
        assert!((along_y(&d.axis_ends()) - 3.0 * along_y(&ends)).abs() < 1e-3);
    }

    #[test]
    fn the_solar_system_hangs_together() {
        let d = Dataset::load(&Source::SolarSystem).unwrap();
        let network = &d.network;
        let find = |name: &str| network.names.iter().position(|n| n == name).unwrap() as u32;
        // Everything but the Sun orbits something.
        assert_eq!(d.draw_links.len(), network.names.len() - 1);
        for (body, center) in [("Io", "Jupiter"), ("Jupiter", "Sun"), ("Vanth", "Orcus")] {
            let link = [find(body), find(center)];
            assert!(network.graph.links().contains(&link), "{body}");
        }
        assert!(network.graph.outgoing(find("Sun")).is_empty());
        assert_eq!(d.arrangement, Arrangement::Orbits);
        assert!(!d.missing.contains(&true) && !d.needs_layout);
        let far = |a: &str, b: &str| {
            let place = |name| Vec3::from_slice(&d.positions[find(name) as usize]);
            place(a).distance(place(b))
        };
        // The Earth's distance is nearly 1 all year, which is 12 here.
        assert!((far("Sun", "Earth") - 12.0).abs() < 0.2);
        assert!(far("Sun", "Mercury") < far("Sun", "Venus"));
        assert!(far("Jupiter", "Io") < far("Jupiter", "Callisto"));
        assert!(far("Jupiter", "Callisto") < far("Jupiter", "Mars"));

        // Saved and opened again, everything is where it was.
        let name = format!("da-solar-{}.{PROJECT}", std::process::id());
        let path = std::env::temp_dir().join(name);
        let view = [("arrangement".to_string(), d.arrangement.word().to_string())];
        da_io::project::save(&path, network, &d.places, &view.into(), None, None).unwrap();
        let again = Dataset::load(&Source::File(path.clone())).unwrap();
        std::fs::remove_file(path).unwrap();
        assert_eq!(again.arrangement, Arrangement::Orbits);
        assert_eq!(again.positions, d.positions);
    }

    #[test]
    fn global_trade_hangs_together() {
        let d = Dataset::load(&Source::GlobalTrade).unwrap();
        let network = &d.network;
        let count = network.names.len();
        assert!(count > 2_000 && d.draw_links.len() > 4_000, "{count}");
        // Every link in the file is there once, and the tool draws them.
        assert_eq!(d.draw_links.len(), network.graph.links().len());
        assert_eq!(d.problems.count, 0, "{:?}", d.problems.messages);

        // Everything says what it is, when it starts, and where that's from.
        let column = |name: &str| {
            let found = network.columns.iter().find(|c| c.name == name);
            &found.unwrap_or_else(|| panic!("no {name}")).values
        };
        let texts = |name: &str| match column(name) {
            Values::Text(texts) => texts,
            _ => panic!("{name} isn't text"),
        };
        let (kinds, sources) = (texts("kind"), texts("source"));
        assert!(kinds.iter().all(|kind| !kind.is_empty()));
        assert!(sources.iter().all(|s| s.starts_with("https://")));
        let Values::Number(starts) = column("start") else {
            panic!("years are numbers");
        };
        let years = -4000.0..=2030.0;
        assert!(starts.iter().all(|s| s.is_some_and(|s| years.contains(&s))));
        for kind in [
            "place", "route", "good", "power", "company", "event", "airport",
        ] {
            assert!(kinds.iter().any(|k| k == kind), "{kind}");
        }

        // From Rome, the links lead to nearly everything. A few networks were really apart.
        let find = |name: &str| network.names.iter().position(|n| n == name);
        let mut around = vec![Vec::new(); count];
        for &[a, b] in network.graph.links() {
            around[a as usize].push(b as usize);
            around[b as usize].push(a as usize);
        }
        let mut seen = vec![false; count];
        let mut todo = vec![find("Rome").unwrap()];
        while let Some(node) = todo.pop() {
            if !std::mem::replace(&mut seen[node], true) {
                todo.extend(&around[node]);
            }
        }
        let apart = |i: &usize| !seen[*i];
        assert!((0..count).filter(apart).count() * 50 < count);
        assert!(apart(&find("Kula ring").unwrap()));

        // On a globe, all but goods and some peoples have a place.
        assert_eq!(d.arrangement, Arrangement::Globe);
        let missing = d.missing.iter().filter(|m| **m).count();
        assert!(missing * 10 < count, "{missing}");
        assert!(!d.needs_layout);
    }

    fn sample(nodes: u32, links: u32, communities: u32) -> Dataset {
        let planted = Planted {
            nodes,
            links,
            communities,
            ..Planted::default()
        };
        Dataset::load(&Source::Generate(planted)).unwrap()
    }

    #[test]
    fn a_random_network_has_a_tool_for_its_links() {
        let d = sample(500, 2_000, 10);
        assert!(
            d.view["node graph"].contains("Link = \"File\""),
            "{:?}",
            d.view
        );
    }

    #[test]
    fn strongest_links_come_first() {
        let d = sample(500, 2_000, 10);
        let strongest = d.network.strength.iter().copied().fold(0.0, f32::max);
        let links = d.network.graph.links();
        let id = links.iter().position(|l| *l == d.draw_links[0]).unwrap();
        assert_eq!(d.network.strength[id], strongest);
        assert_eq!(d.draw_links.len(), 2_000);
    }

    #[test]
    fn landmarks_are_the_busiest_nodes() {
        let d = sample(500, 2_000, 10);
        assert_eq!(d.landmarks.len(), LANDMARKS);
        let most = (0..500).map(|n| d.network.degree(n)).max().unwrap();
        assert_eq!(d.network.degree(d.landmarks[0]), most);
    }

    #[test]
    fn a_single_node_works() {
        assert!(sample(1, 0, 1).radius >= 1.0);
    }

    #[test]
    fn tables_with_coordinates_go_on_a_globe() {
        let path = std::env::temp_dir().join(format!("da-app-{}.csv", std::process::id()));
        std::fs::write(&path, "town,lat,lon\nx,10,20\ny,NA,5\nz,11,21\n").unwrap();
        let d = Dataset::load(&Source::File(path.clone())).unwrap();
        assert_eq!(d.arrangement, Arrangement::Globe);
        assert_eq!((d.missing_count(), d.hidden[1]), (1, true));
        assert!(!d.needs_layout && d.table.is_some());
        // The hidden one doesn't pull the center toward the middle of the globe.
        assert!(d.center.length() > 29.0 && d.place(1).distance(d.center) < 1e-3);
        let links = TableChoice {
            rows: Some(Rows::Links),
            ..d.table_choice()
        };
        let d = Dataset::load(&Source::Table(path.clone(), links)).unwrap();
        assert!(d.needs_layout && d.arrangement == Arrangement::Links);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn a_globe_can_go_by_other_columns() {
        let mut d = towns();
        let names = |a: &str, b: &str| Some([a.to_string(), b.to_string()]);
        assert_eq!(d.globe_names(), names("lon", "lat"));
        let usual = d.positions.clone();
        d.globe = names("size", "lat");
        assert!(d.place_on_globe() && d.positions != usual);
        assert_eq!(d.globe_names(), names("size", "lat"));
        // The last has no size.
        assert_eq!(d.missing, [false, false, false, true]);
        // Without any that are known, it begins with what could be degrees.
        let known = d.coordinates.take();
        d.globe = None;
        assert_eq!(d.globe_columns(), None);
        let [a, b] = d.globe_guess().unwrap();
        assert!(a != b && d.numbers_named(&[a, b]).is_some());
        d.coordinates = known;
        // Words are no good, and neither is a column that isn't there.
        for other in ["kind", "none"] {
            d.globe = names(other, "lat");
            assert_eq!(d.globe_names(), names("lon", "lat"));
        }
        // Projects keep it.
        let view = [
            ("arrangement", "globe"),
            ("globe longitude", "size"),
            ("globe latitude", "lat"),
        ];
        d.view = view.map(|(a, b)| (a.into(), b.into())).into();
        d.restore();
        assert_eq!(d.globe_names(), names("size", "lat"));
        assert_eq!(d.missing, [false, false, false, true]);
    }

    /// Four towns; the last has no size.
    fn towns() -> Dataset {
        let text = "town,size,kind,lat,lon\na,1,x,0,0\nb,10,y,60,30\nc,100,x,30,15\nd,,x,0,0\n";
        let folder = std::env::temp_dir();
        let unique = std::thread::current()
            .name()
            .unwrap_or("x")
            .replace(':', "-");
        let path = folder.join(format!("da-{}-{unique}.csv", std::process::id()));
        std::fs::write(&path, text).unwrap();
        let d = Dataset::load(&Source::File(path.clone())).unwrap();
        std::fs::remove_file(path).unwrap();
        d
    }

    fn column(d: &Dataset, name: &str, log: bool) -> Along {
        Along::Column {
            column: d
                .network
                .columns
                .iter()
                .position(|c| c.name == name)
                .unwrap(),
            part: Part::Whole,
            log,
        }
    }

    #[test]
    fn columns_decide_places() {
        let mut d = towns();
        let along = [
            column(&d, "size", true),
            column(&d, "kind", false),
            Along::Flat,
        ];
        d.place_on_axes(along, d.positions.clone());
        let half = d.half_size();
        assert_eq!(d.place(0), Vec3::new(-half, -half, 0.0));
        assert_eq!(d.place(1), Vec3::new(0.0, half, 0.0));
        assert_eq!(d.place(2), Vec3::new(half, -half, 0.0));
        assert_eq!(d.hidden, [false, false, false, true]);
        assert_eq!(d.origin(), [-half, -half, 0.0]);
        assert_eq!(d.axis_ends().len(), 4);
        // What's saved can be read back.
        for a in along.into_iter().chain([Along::Links, Along::Random]) {
            assert_eq!(d.read_along(&d.write_along(a)), a);
        }
        assert_eq!(d.read_along("column||even|gone"), Along::Flat);
        let kind = d.read_along("column|month of year|log|kind");
        assert_eq!(kind, column(&d, "kind", false));
    }

    #[test]
    fn maps_keep_their_shape() {
        let mut d = towns();
        let along = [
            column(&d, "lon", false),
            column(&d, "lat", false),
            Along::Flat,
        ];
        d.place_on_axes(along, d.positions.clone());
        let size = |i: usize| d.lanes[i].as_ref().unwrap().half;
        // 30 degrees by 60, at a middle latitude of 30.
        let expected = 0.5 * 30f32.to_radians().cos();
        assert!((size(0) / size(1) - expected).abs() < 1e-3);
        // Two towns at the same spot are pulled apart.
        assert_ne!(d.place(0), d.place(3));
        d.spread = false;
        d.place_on_axes(along, d.positions.clone());
        assert_eq!(d.place(0), d.place(3));
    }

    #[test]
    fn axes_meet_at_zero() {
        // The sample has numbers on both sides of zero.
        let mut d = Dataset::load(&Source::Sample(Sample::default())).unwrap();
        let along = ["int1", "int2", "float1"].map(|name| column(&d, name, false));
        d.spread = false;
        d.place_on_axes(along, d.positions.clone());
        let origin = d.origin();
        // Nodes just above zero are just above where the axes meet.
        for (i, name) in ["int1", "int2", "float1"].into_iter().enumerate() {
            let column = d.network.columns.iter().find(|c| c.name == name).unwrap();
            let Values::Number(numbers) = &column.values else {
                unreachable!("{name} has numbers");
            };
            for (number, place) in numbers.iter().zip(&d.positions) {
                let is_above = number.unwrap() > 0.0;
                assert_eq!(is_above, place[i] > origin[i], "{name}: {number:?}");
            }
        }
    }

    #[test]
    fn any_direction_can_be_random() {
        let mut d = towns();
        let along = [Along::Random, column(&d, "size", false), Along::Random];
        d.place_on_axes(along, d.positions.clone());
        let half = d.half_size();
        for node in 0..3 {
            let place = d.place(node);
            assert!(place.abs().max_element() <= half);
            assert_ne!(place.x, place.z);
        }
        assert_ne!(d.place(0).x, d.place(1).x);
        assert_eq!((d.place(0).y, d.place(2).y), (-half, half));
        assert_eq!(d.origin(), [0.0, -half, 0.0]);
        // Doing it again changes nothing.
        let before = d.positions.clone();
        d.place_on_axes(along, before.clone());
        assert_eq!(d.positions, before);
    }

    #[test]
    fn links_can_decide_some_directions() {
        let mut d = towns();
        let along = [column(&d, "size", false), Along::Links, Along::Flat];
        let places = vec![[7.0, 8.0, 9.0, 0.0]; 4];
        d.place_on_axes(along, places);
        assert_eq!(d.place(2), Vec3::new(d.half_size(), 8.0, 0.0));
    }

    #[test]
    fn sizes_can_come_from_a_column() {
        let mut d = towns();
        let by_links = d.radii.clone();
        d.sizes = vec![(SizeBy::Column("size".into()), vec![true; d.radii.len()])];
        d.resize();
        let Values::Number(sizes) = &(d.network.columns.iter())
            .find(|c| c.name == "size")
            .unwrap()
            .values
        else {
            panic!("sizes are numbers");
        };
        let largest = d.landmarks[0] as usize;
        assert!(
            sizes
                .iter()
                .flatten()
                .all(|s| *s <= sizes[largest].unwrap())
        );
        assert_eq!(d.radii[largest], 1.0);
        // Without a value it's small, but there.
        let unknown = sizes.iter().position(Option::is_none).unwrap();
        assert_eq!(d.radii[unknown], 0.12);
        // Another tool makes some of them larger, whatever came before.
        let some = (0..d.radii.len()).map(|n| n != largest).collect();
        d.sizes.push((SizeBy::Custom(4.0), some));
        d.resize();
        assert_eq!((d.radii[largest], d.radii[unknown]), (1.0, 4.0 * ALONE));
        d.sizes.clear();
        d.resize();
        assert_eq!(d.radii, by_links);
    }

    #[test]
    fn nodes_without_links_can_be_hidden() {
        let mut d = towns();
        // Without any links that would hide everyone, so it does nothing.
        d.set_hide_unlinked(true);
        assert_eq!((d.hides_unlinked(), d.unlinked), (false, 4));
        assert_eq!(d.hidden, [false; 4]);
        let mut network = (*d.network).clone();
        network.graph = da_core::Graph::new(4, vec![[1, 3]]).unwrap();
        network.strength = vec![1.0];
        let looks = Looks::new(&network);
        d.relink(network, looks);
        assert_eq!(
            (d.hidden.clone(), d.unlinked),
            (vec![true, false, true, false], 2)
        );
        // It adds to those without a value: here node 3 has no size.
        let along = [column(&d, "size", true), Along::Flat, Along::Flat];
        d.place_on_axes(along, d.positions.clone());
        assert_eq!(d.hidden, [true, false, true, true]);
        assert_eq!(d.missing_count(), 1);
        d.set_hide_unlinked(false);
        assert_eq!(d.hidden, [false, false, false, true]);
    }

    /// Save a dataset the way the app does, with `view`, and open it again.
    fn saved_and_opened(d: &Dataset, view: &BTreeMap<String, String>, name: &str) -> Dataset {
        let path = std::env::temp_dir().join(format!("da-{}-{name}.network", std::process::id()));
        let (network, history) = d.as_saved()();
        let repository = d.files.as_ref().map(|f| &*f.repository);
        da_io::project::save(
            &path,
            &network,
            &d.places,
            view,
            history.as_deref(),
            repository,
        )
        .unwrap();
        let again = Dataset::load(&Source::File(path.clone())).unwrap();
        std::fs::remove_file(&path).unwrap();
        again
    }

    fn same_kind() -> Linker {
        Linker::Same(da_analysis::linking::Same {
            details: vec![da_analysis::linking::Detail {
                column: Some("kind".into()),
                within: 0.0,
            }],
            all: false,
        })
    }

    #[test]
    fn links_come_back_with_the_tools_that_make_them() {
        let mut d = towns();
        assert!(d.draw_links.is_empty() && d.parts.is_empty());
        let places = d.positions.clone();
        let made = d.want_links(vec![Making::everyone(same_kind())]).make();
        assert_eq!(d.take_links(made), Some(true));
        assert_eq!(d.network.graph.links(), [[0, 2], [0, 3], [2, 3]]);
        assert_eq!((d.directed_links(), &d.positions), (0, &places));
        assert!(d.radii[1] < d.radii[0]);
        // Once more changes nothing.
        let made = d.want_links(vec![Making::everyone(same_kind())]).make();
        assert_eq!(d.take_links(made), Some(false));

        // The file has none of its own, and without the tool there are none.
        assert!(d.as_saved()().0.graph.links().is_empty());
        let mut filter = Filter::usual();
        let without = saved_and_opened(&d, &as_view(&filter), "no-tool");
        assert!(without.draw_links.is_empty() && without.places == d.places);
        filter.insert_first(Step::Link(same_kind()));
        let with = saved_and_opened(&d, &as_view(&filter), "tool");
        assert_eq!(with.network.graph.links(), d.network.graph.links());
        assert_eq!(with.places, d.places);
        assert_eq!(with.parts, d.parts);
    }

    #[test]
    fn older_projects_get_tools_for_their_links() {
        // The first link was in the file, and a rule made the others.
        let mut d = towns();
        d.own = Arc::new(Own {
            links: vec![[1, 0], [0, 2], [0, 3], [2, 3]],
            strength: vec![1.0; 4],
            undirected: false,
        });
        let view = |entries: &[(&str, &str)]| -> BTreeMap<String, String> {
            let entries = entries.iter().map(|(a, b)| (a.to_string(), b.to_string()));
            entries.collect()
        };
        let again = saved_and_opened(
            &d,
            &view(&[("rule links from", "1"), ("rule", "kind")]),
            "rule",
        );
        assert_eq!(
            again.network.graph.links(),
            [[1, 0], [0, 2], [0, 3], [2, 3]]
        );
        let linkers: Vec<&Linker> = again.parts.iter().map(|p| &p.making.linker).collect();
        assert_eq!(linkers, [&Linker::File, &same_kind()]);
        assert_eq!((again.own.links.len(), again.directed_links()), (1, 1));

        // The tool that made them stays where it was, and gets what it went by.
        let old = "[[boxes]]\nat = [0.0, 0.0]\nstep.Start = \"Everything\"\n\
                   [[boxes]]\nat = [240.0, 0.0]\nstep.Analyze = \"Connect\"\n\
                   [[boxes]]\nat = [500.0, 0.0]\nstep.Show = \"FadeRest\"\n\
                   [[wires]]\nfrom = 0\nto = 1\ninput = 0\n\
                   [[wires]]\nfrom = 1\nto = 2\ninput = 0\n";
        let old = [
            ("rule links from", "1"),
            ("rule", "kind"),
            ("node graph", old),
        ];
        let again = saved_and_opened(&d, &view(&old), "connect");
        assert_eq!(again.draw_links.len(), 4);
        let filter: Filter = toml::from_str(&again.view["node graph"]).unwrap();
        let steps = filter.tools.iter().map(|b| &b.step);
        let count = steps.filter(|s| matches!(s, Step::Link(_))).count();
        assert_eq!(count, 2);

        // Nonsense is ignored: then they're all from the file.
        for from in ["99", "-1"] {
            let again = saved_and_opened(
                &d,
                &view(&[("rule links from", from), ("rule", "kind")]),
                "x",
            );
            assert_eq!((again.own.links.len(), again.parts.len()), (4, 1));
        }
    }

    #[test]
    fn a_saved_globe_still_hides_the_same_nodes() {
        let path = std::env::temp_dir().join(format!("da-globe-{}.csv", std::process::id()));
        std::fs::write(&path, "town,lat,lon\nx,10,20\ny,NA,5\nz,11,21\n").unwrap();
        let before = Dataset::load(&Source::File(path.clone())).unwrap();
        let saved = path.with_extension(PROJECT);
        let view = BTreeMap::from([("arrangement".into(), before.arrangement.word().into())]);
        da_io::project::save(&saved, &before.network, &before.places, &view, None, None).unwrap();
        let after = Dataset::load(&Source::File(saved.clone())).unwrap();
        assert_eq!(after.arrangement, Arrangement::Globe);
        assert_eq!(after.hidden, before.hidden);
        assert_eq!(after.positions, before.positions);
        std::fs::remove_file(path).unwrap();
        std::fs::remove_file(saved).unwrap();
    }

    #[test]
    fn lock_files_are_named_by_folder() {
        assert_eq!(title_of(Path::new("/code/engine/Cargo.lock")), "engine");
        assert_eq!(title_of(Path::new("/data/friends.csv")), "friends");
    }

    #[test]
    fn opens_this_repositorys_lock_file() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../Cargo.lock");
        let d = Dataset::load(&Source::File(path)).unwrap();
        assert!(d.needs_layout && d.saved_at.is_none());
        assert!(d.network.names.len() > 100);
    }

    /// Two versions of a table of links: `c` is only in the first, `d` in the second.
    /// Tests run at the same time, so each says what to call its folder.
    fn with_versions(test: &str) -> Dataset {
        let folder = format!("da-versions-{test}-{}", std::process::id());
        let folder = std::env::temp_dir().join(folder);
        std::fs::create_dir_all(&folder).unwrap();
        let paths = [folder.join("v1.csv"), folder.join("v2.csv")];
        std::fs::write(&paths[0], "source,target\na,b\nb,c\n").unwrap();
        std::fs::write(&paths[1], "source,target\na,b\na,d\n").unwrap();
        let d = Dataset::load(&Source::Versions(paths.to_vec())).unwrap();
        std::fs::remove_dir_all(&folder).unwrap();
        d
    }

    #[test]
    fn versions_share_places() {
        let mut d = with_versions("versions_share_places");
        assert_eq!(d.network.names, ["a", "b", "c", "d"]);
        assert_eq!(d.versions.as_ref().unwrap().now, 1);
        assert_eq!((d.node_count(), d.unlinked), (3, 0));
        assert_eq!(d.hidden, [false, false, true, false]);
        assert!(d.needs_layout);
        assert_eq!(d.network_for_places().graph.links().len(), 3);
        let places: Vec<[f32; 4]> = (0..4).map(|i| [i as f32 * 5.0, 1.0, 0.0, 0.0]).collect();
        d.move_to(places.clone());
        assert_ne!(d.positions[2], places[2], "out of the way");

        d.go_to_version(0);
        assert_eq!(d.positions[..3], places[..3]);
        assert_eq!(d.hidden, [false, false, false, true]);
        assert_eq!(d.draw_links, [[0, 1], [1, 2]]);
        d.go_to_version(1);
        assert_eq!(d.positions[3], places[3]);
        assert_eq!(d.places, places);
    }

    #[test]
    fn versions_survive_saving() {
        let mut d = with_versions("versions_survive_saving");
        d.go_to_version(0);
        let folder = std::env::temp_dir().join(format!("da-v-saved-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("x.network");
        let view = BTreeMap::from([("version".to_string(), "0".to_string())]);
        let history = d.versions.as_ref().map(|v| &*v.history);
        da_io::project::save(&path, &d.network, &d.places, &view, history, None).unwrap();
        let mut opened = Dataset::load(&Source::File(path)).unwrap();
        std::fs::remove_dir_all(&folder).unwrap();
        assert_eq!(opened.network, d.network);
        assert_eq!(opened.hidden, d.hidden);
        opened.go_to_version(1);
        d.go_to_version(1);
        assert_eq!(opened.network, d.network);
    }

    #[test]
    fn comparing_shows_what_is_gone() {
        let mut d = with_versions("comparing_shows_what_is_gone");
        let places: Vec<[f32; 4]> = (0..4).map(|i| [i as f32 * 5.0, 1.0, 0.0, 0.0]).collect();
        d.move_to(places.clone());
        d.compare_with(Some(0));
        let names = |d: &Dataset, nodes: &[u32]| -> Vec<String> {
            nodes
                .iter()
                .map(|&n| d.network.names[n as usize].clone())
                .collect()
        };
        let c = d.compared().unwrap();
        assert_eq!(names(&d, &c.gone), ["c"]);
        assert_eq!(names(&d, &c.appeared), ["d"]);
        assert_eq!(c.is_new([0, 3]), Some(true));
        assert_eq!(c.is_new([1, 2]), Some(false));
        assert_eq!(c.is_new([0, 1]), None);
        // It's seen where it was, but the network is still that of one version.
        assert_eq!(d.positions, places);
        assert_eq!(d.links_to_draw().len(), 3);
        assert_eq!((d.node_count(), d.draw_links.len()), (3, 2));

        // The other way around, it's still from the earlier to the later.
        d.go_to_version(0);
        assert!(d.compared().unwrap().is_same(), "with itself");
        d.compare_with(Some(1));
        assert_eq!(names(&d, &d.compared().unwrap().gone), ["c"]);
        assert_eq!(d.compared().unwrap().ghosts, [false, false, false, true]);
        d.compare_with(None);
        assert_eq!(d.links_to_draw().len(), 2);
        assert_eq!(d.hidden, [false, false, false, true]);
    }

    #[test]
    fn links_without_direction_stay_that_way() {
        let folder = std::env::temp_dir().join(format!("da-undirected-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("x.json");
        let text = r#"{"directed":false,"nodes":[{"id":"a"},{"id":"b"}],
            "links":[{"source":"a","target":"b"}]}"#;
        std::fs::write(&path, text).unwrap();
        let d = Dataset::load(&Source::File(path.clone())).unwrap();
        assert!(!d.has_direction() && d.directed_links() == 0 && d.needs_layout);
        let several = Dataset::load(&Source::Versions(vec![path.clone(), path])).unwrap();
        assert!(!several.has_direction());

        let saved = folder.join("saved.network");
        let view = BTreeMap::from([(UNDIRECTED.to_string(), "true".to_string())]);
        da_io::project::save(&saved, &d.network, &d.places, &view, None, None).unwrap();
        let again = Dataset::load(&Source::File(saved)).unwrap();
        std::fs::remove_dir_all(&folder).unwrap();
        assert!(!again.has_direction());
    }

    #[test]
    fn a_folder_opens_with_its_files_and_comes_back() {
        let folder = std::env::temp_dir().join(format!("da-files-{}", std::process::id()));
        std::fs::create_dir_all(folder.join("code/src")).unwrap();
        let write = |name: &str, text: &str| std::fs::write(folder.join(name), text).unwrap();
        write(
            "code/src/main.c",
            "#include \"util.h\"\n#include \"more.h\"\n",
        );
        write("code/src/util.h", "");
        write("code/more.h", "");
        let mut d = Dataset::load(&Source::File(folder.join("code"))).unwrap();
        assert_eq!(
            (d.title.as_str(), d.node_count(), d.draw_links.len()),
            ("code", 3, 2)
        );
        assert_eq!(d.arrangement, Arrangement::Folders);
        assert_eq!(d.files.as_ref().unwrap().counts, [3, 2]);
        assert_eq!(d.directed_links(), 2);
        assert!(!d.needs_layout);
        assert_eq!(d.parts.len(), 1);
        assert_eq!(d.parts[0].making.linker, Linker::Code("C and C++".into()));

        // Without commits nothing changed together.
        let link = |d: &mut Dataset, linker| {
            let made = d.want_links(vec![Making::everyone(linker)]).make();
            assert_eq!(d.take_links(made), Some(true));
        };
        link(&mut d, Linker::Together);
        assert_eq!((d.draw_links.len(), d.directed_links()), (0, 0));
        // An older project says what files were linked by, next to those links.
        let old = [("arrangement", "folders"), ("wires", "together")];
        let old = old.map(|(a, b)| (a.to_string(), b.to_string())).into();
        let again = saved_and_opened(&d, &old, "together");
        assert_eq!(again.draw_links.len(), 0);
        assert_eq!(again.parts[0].making.linker, Linker::Together);
        link(&mut d, Linker::Imports);
        assert_eq!(d.directed_links(), 2);

        let path = folder.join("saved.network");
        let view = BTreeMap::from([
            ("arrangement".to_string(), "folders".to_string()),
            ("wires".into(), "imports".into()),
        ]);
        let history = d.versions.as_ref().map(|v| &*v.history);
        let repository = d.files.as_ref().map(|f| &*f.repository);
        da_io::project::save(&path, &d.network, &d.places, &view, history, repository).unwrap();
        let again = Dataset::load(&Source::File(path)).unwrap();
        std::fs::remove_dir_all(&folder).unwrap();
        assert_eq!(again.shown_folders(), d.shown_folders());
        assert_eq!(again.places, d.places);
        assert_eq!(again.draw_links, d.draw_links);
    }

    /// Commit everything in a folder.
    fn commit(folder: &Path, message: &str) {
        let who = ["-c", "user.name=T", "-c", "user.email=t@example.com"];
        let lines = [
            vec!["init", "-q"],
            vec!["add", "-A"],
            [&who[..], &["commit", "-q", "-m", message]].concat(),
        ];
        for line in lines {
            let mut git = std::process::Command::new("git");
            let status = git.arg("-C").arg(folder).args(line).status();
            assert!(status.unwrap().success());
        }
    }

    #[test]
    fn colors_go_by_any_detail() {
        use da_core::{Column, Graph};
        let column = |name: &str, values| Column {
            name: name.into(),
            values,
        };
        let numbers = |v: [f64; 4]| Values::Number(v.map(Some).to_vec());
        let columns = vec![
            column("lat", numbers([1.0, 2.0, 3.0, 4.0])),
            column("lon", numbers([-10.0, 275.0, 0.0, 999.0])),
            column(
                "when",
                Values::Time(vec![Some(0), None, Some(50), Some(100)]),
            ),
        ];
        let graph = Graph::new(4, vec![[0, 1], [0, 2]]).unwrap();
        let names = (0..4).map(|i| i.to_string()).collect();
        let network = Network::new(graph, names, vec![1.0; 2], columns).unwrap();
        let mut d = Dataset::new("x".into(), network, vec![[0.0; 4]; 4]);
        // One in four isn't real, which is too many to guess that it's a place.
        d.coordinates = Some((0, 1));
        let ramp = |color| {
            let look = Appearance {
                color,
                ..Appearance::default()
            };
            let ramp = d.coloring_by(&look).unwrap().ramp.unwrap();
            (ramp.low, ramp.high, ramp.is_time, ramp.has_missing)
        };
        assert_eq!(ramp(ColorBy::Links), (0.0, 2.0, false, false));
        let by = |name: &str| ColorBy::Column(name.into());
        assert_eq!(ramp(by("when")), (0.0, 100.0, true, true));
        // 275 is 85 to the west.
        assert_eq!(ramp(by("lon")), (-85.0, 0.0, false, true));
    }

    #[test]
    fn a_tool_brings_in_the_history_of_a_folder() {
        let folder = std::env::temp_dir().join(format!("da-again-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let write = |name: &str, text: &str| std::fs::write(folder.join(name), text).unwrap();
        write("a.ts", "import './b';\n");
        write("b.ts", "");
        write("c.py", "import d\n");
        write("d.py", "");
        commit(&folder, "One");
        write("a.ts", "import './b';\n\n");
        write("b.ts", "\n");
        commit(&folder, "Two");
        write("new.txt", "");

        // To begin with it's what's on the disk, with a tool for each language.
        let d = Dataset::load(&Source::File(folder.clone())).unwrap();
        let has = |d: &Dataset, name: &str| d.network.columns.iter().any(|c| c.name == name);
        let files = d.files.as_ref().unwrap();
        assert_eq!((d.node_count(), d.draw_links.len()), (5, 2));
        assert!(files.system().is_none() && has(&d, "last saved") && !has(&d, "commits"));
        let steps = |d: &Dataset| -> Vec<Step> {
            let filter: Filter = toml::from_str(&d.view["node graph"]).unwrap();
            filter.tools.into_iter().map(|b| b.step).collect()
        };
        let code = |name: &str| Step::Link(Linker::Code(name.into()));
        let git = Step::History("Git".into());
        let first = steps(&d);
        assert!(first.contains(&code("Python")) && first.contains(&code("TypeScript")));
        assert!(!first.contains(&git));
        assert_eq!(
            files.offers(),
            [git.clone(), code("Python"), code("TypeScript")]
        );

        // With the history it's what Git knows, and the tools stay as they were.
        let again = |d: &Dataset, with_history, arrangement: &str| {
            let mut view = d.view.clone();
            view.insert("arrangement".into(), arrangement.into());
            view.insert("selected nodes".into(), "4".into());
            let again = Again {
                folder: folder.clone(),
                with_history,
                title: "mine".into(),
                saved_at: None,
                rescued: false,
                view,
            };
            Dataset::load(&Source::Again(Box::new(again))).unwrap()
        };
        let old = again(&d, true, "folders");
        let files = old.files.as_ref().unwrap();
        assert_eq!(
            (files.system(), files.repository.commits.len()),
            (Some("Git"), 2)
        );
        assert_eq!((old.node_count(), old.draw_links.len()), (4, 2));
        assert!(has(&old, "commits") && !old.view.contains_key("selected nodes"));
        assert_eq!((old.title.as_str(), steps(&old)), ("mine", first));
        assert_eq!(old.arrangement, Arrangement::Folders);
        let old = again(&d, true, "links");
        assert!(old.needs_layout && old.arrangement == Arrangement::Links);
        let back = again(&old, false, "folders");
        assert_eq!(back.node_count(), 5);
        assert!(back.files.as_ref().unwrap().system().is_none());

        // Projects from before there was such a tool get one for the history they have.
        let earlier = BTreeMap::from([(crate::links::HAS_LINKS.into(), "true".into())]);
        let project = saved_and_opened(&old, &earlier, "history");
        assert!(steps(&project).contains(&git));
        let mut later = earlier;
        later.insert(crate::links::HAS_HISTORY.into(), "true".into());
        let project = saved_and_opened(&old, &later, "without");
        assert!(!project.view.contains_key("node graph"));

        // Only the history is there, so that's what it opens with.
        let bare = folder.join(".git");
        let bare = Dataset::load(&Source::Repository(bare)).unwrap();
        assert_eq!(bare.node_count(), 4);
        assert!(steps(&bare).contains(&git));
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
