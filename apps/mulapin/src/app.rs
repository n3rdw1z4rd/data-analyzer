//! The window: what it remembers, and what happens each frame.
//!
//! - `arrange`: where nodes go, and when they show.
//! - `bars`: how things look, and what's going on.
//! - `tools`: the node graph, which filters nodes.
//! - `cube`: the cube in the 3D view, to look from another side.
//! - `files`: a repository's files, their folders and commits.
//! - `matching`: connecting nodes with similar details.
//! - `menu`: the menus, and every command in them.
//! - `navigate`: where the camera looks.
//! - `panel`: what's in some of the analyses, and the selected node.
//! - `flight`: flying through the network.
//! - `graphs`: node graphs in files of their own.
//! - `linkers`: tools that make links.
//! - `scaling`: stretching everything out.
//! - `start`: the tool that everything begins with.
//! - `view`: the 3D view.
//! - `work`: the Work Panel, with the node graph and the table.

mod analyses;
mod arrange;
mod bars;

mod communities;
mod compare;
mod container;
mod cube;
mod details;
mod files;
mod finding;
mod flight;
mod gradients;
mod graphs;
mod histories;
mod inspector;
mod keys;
mod layers;
mod legend;
mod linkers;
pub(crate) mod looks;
mod matching;
mod menu;
mod navigate;
mod odd;
pub mod older;
mod panel;
mod pins;
mod removing;
mod scaling;
mod searching;
mod several;
mod source;
mod switching;
mod tidy;
mod time;
mod tools;
mod unsaved;
pub mod values;
mod versions;
mod view;
mod windows;
mod words;
mod work;

use std::collections::{BTreeMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::time::Instant;

use da_analysis::filter::{ColorBy, SizeBy};
use da_core::generate::Planted;
use da_core::sample::Sample;
use da_render::{FrameInput, MARKED, NetworkRenderer, NodeStyle, OrbitCamera, Settings};
use eframe::{egui, egui_wgpu, wgpu};
use glam::Vec3;

use crate::bench::Bench;
use crate::color::{FADED, Paint, best_column, best_measure};
use crate::dataset::{Arrangement, Dataset, NAMES_ARE, PROJECT, Source, UNDIRECTED};
use crate::detail::Detail;
use crate::jobs::{Job, LayoutJob};
use crate::key_nodes::Measure;
use crate::pins::Spot;
use crate::recent::Recent;
use crate::repository::{Container, Hidden};
use crate::rescue::Kept;
use crate::sources;
use crate::table::Table;
use crate::timeline::Timeline;

/// Radians per second when the camera orbits by itself.
const TURN_SPEED: f32 = 0.35;

/// Everything the window remembers between frames.
pub struct App {
    gpu: egui_wgpu::RenderState,
    renderer: NetworkRenderer,
    machine: String,

    /// Settings for generating a sample.
    sample: Sample,
    loading: Option<Job<Dataset>>,
    /// The file or folder being opened, to remember once it's open.
    opening: Option<PathBuf>,
    recent: Recent,
    saving: Option<Job<PathBuf>>,
    /// How things were when they were last safe.
    unsaved: unsaved::Unsaved,
    /// What waits for an answer about unsaved pins.
    leaving: Option<unsaved::Leaving>,
    /// What's kept between starts.
    session: unsaved::Session,
    layout: Option<LayoutJob>,
    /// The last thing that went wrong.
    error: Option<String>,
    /// The last thing that went right.
    message: Option<String>,

    dataset: Option<Dataset>,
    table: Option<Table>,
    /// The colors that tools give to nodes.
    paint: Paint,
    /// The column used as time, if one is.
    timeline: Option<Timeline>,
    /// Which details connect the selected node to others.
    matching: matching::Matching,
    /// What tools did that were taken out, for Undo.
    /// What tools that are switched off had decided.
    resting: switching::Resting,
    removed: removing::Removed,
    /// Links for everyone, being worked out.
    linking: linkers::Linking,
    /// The folder couldn't be read with or without its history, as tools ask for.
    history_refused: bool,
    /// An analysis going on in the background.
    finding: finding::Finding,
    /// The analyses in the node graph, and which nodes each works on.
    analyses: analyses::Analyses,
    /// The files, for tools that look inside them.
    searching: searching::Searching,
    /// How fine the communities to look for are.
    communities_detail: f64,
    /// Which list of key nodes is showing.
    key_list: keys::List,
    /// Which list of differences is shown.
    compare_list: compare::List,
    /// What decided the colors before comparing versions.
    color_before: Option<ColorBy>,
    /// The column whose groups to compare with for odd ones, if one was chosen.
    odd_by: Option<usize>,
    /// Which list of odd ones is showing.
    odd_list: odd::List,
    /// Which way links point: to what's needed, or to what needs it.
    links_reversed: bool,
    /// Which list of dependencies is showing.
    layer_list: layers::List,
    /// Show only the commits that changed this file as well as the selected one.
    commits_with: Option<u32>,
    /// Pairs of files that change together without an import, and the version and
    /// wires they're for.
    hidden_pairs: Option<(usize, Vec<Hidden>)>,
    /// Where nodes were while links or the file decided that, to go back to with Undo.
    link_places: Option<Vec<[f32; 4]>>,
    /// Nodes gliding to a new arrangement.
    moving: Option<arrange::Moving>,

    camera: OrbitCamera,
    /// The focus and distance the camera is gliding to, if it is.
    glide: Option<(Vec3, f32)>,
    /// The yaw and pitch that the camera turns to.
    turn: Option<(f32, f32)>,
    /// Something was just opened, so everything is kept in view while it gets arranged.
    following: bool,
    /// The part of the 3D view that the inspector leaves free.
    free: inspector::Free,
    /// Don't slide the view to what the inspector leaves free, until it goes somewhere.
    holds_still: bool,
    /// Width over height of the 3D view.
    aspect: f32,
    settings: Settings,
    links_percent: f32,
    show_names: bool,
    /// Which nodes nothing covers, and where their names are.
    sight: view::Sight,
    work: work::Work,
    tools: tools::Tools,
    /// A node graph from a file, until all it asks for is there.
    graph_opening: Option<graphs::Opening>,
    /// The tools whose legend shows every color, not only the main ones.
    legends_open: HashSet<egui_snarl::NodeId>,
    inspector: inspector::Inspector,
    /// The small window that's open.
    window: Option<windows::Window>,
    /// A menu or list was open when this frame began, so Esc is meant for that.
    menu_open: bool,
    /// Draw fewer links while the view moves, to keep it smooth.
    fewer_when_moving: bool,
    detail: Detail,
    /// When the view last changed.
    moved: Option<Instant>,
    /// A layout moved the nodes since the last frame.
    nodes_moved: bool,
    /// What was asked for last frame, to notice changes. Links drawn may differ.
    wanted: Option<FrameInput>,
    /// The eye distance and view size `detail` last searched at.
    searched_at: (f32, [u32; 2]),
    turning: bool,
    /// Going on while flying.
    flight: Option<flight::Flight>,
    vsync: bool,
    selected: Option<u32>,
    /// Nodes selected together, instead of a single one.
    several: several::Several,
    /// Look at the selection once no more is being added to it.
    look_later: bool,
    /// When scrolling last changed the scale, and along which axis.
    scaled: Option<(Instant, usize)>,
    /// Where dragging a rectangle around nodes began, while that's going on.
    area: Option<egui::Pos2>,
    /// The selected folder, if one is selected instead of a node.
    container: Option<Container>,
    hovered: Option<u32>,
    /// The folder whose name is under the pointer.
    hovered_folder: Option<usize>,

    /// The picture egui shows, and what it was drawn from.
    picture: Option<(egui::TextureId, FrameInput)>,
    /// The network or its looks changed, so the picture is out of date.
    stale: bool,
    /// Where the pointer was at the last pick, to skip repeats.
    picked_at: Option<([f32; 2], FrameInput)>,

    frames_ms: VecDeque<f32>,
    last_frame: Instant,
    gpu_ms: Option<f32>,
    bench: Option<Bench>,
    quit_after_bench: bool,
    report: Option<String>,
}

impl App {
    /// Open files or something made up, or else the last session. Measure drawing speed if
    /// asked.
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        mut files: Vec<PathBuf>,
        sample: Option<Sample>,
        planted: Option<Planted>,
        bench: bool,
    ) -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        let gpu = cc
            .wgpu_render_state
            .clone()
            .ok_or("the window has no GPU device")?;
        let renderer = NetworkRenderer::new(&gpu.device, &gpu.queue)?;
        let info = gpu.adapter.get_info();
        cc.egui_ctx.set_theme(egui::Theme::Dark);
        cc.egui_ctx.set_fonts(monospaced());
        // Always show scroll bars faintly, so it's clear that there's more to see.
        cc.egui_ctx.all_styles_mut(|style| {
            let scroll = &mut style.spacing.scroll;
            scroll.dormant_handle_opacity = 0.35;
            scroll.dormant_background_opacity = 0.0;
        });
        let mut app = Self {
            machine: format!(
                "{} ({:?}), {}",
                info.name,
                info.backend,
                std::env::consts::OS
            ),
            gpu,
            renderer,
            sample: sample.clone().unwrap_or_default(),
            loading: None,
            opening: None,
            recent: Recent::load(),
            saving: None,
            unsaved: unsaved::Unsaved::default(),
            leaving: None,
            session: unsaved::Session::default(),
            layout: None,
            error: None,
            message: None,
            dataset: None,
            table: None,
            paint: Paint::default(),
            timeline: None,
            matching: matching::Matching::default(),
            removed: removing::Removed::default(),
            resting: switching::Resting::default(),
            linking: linkers::Linking::default(),
            history_refused: false,
            finding: finding::Finding::default(),
            analyses: analyses::Analyses::default(),
            searching: searching::Searching::default(),
            communities_detail: 1.0,
            key_list: keys::List::Nodes(Measure::Paths),
            compare_list: compare::List::default(),
            color_before: None,
            odd_by: None,
            odd_list: odd::List::Links,
            links_reversed: false,
            layer_list: layers::List::NeededBy,
            commits_with: None,
            hidden_pairs: None,
            link_places: None,
            moving: None,
            camera: OrbitCamera::default(),
            glide: None,
            turn: None,
            following: false,
            free: inspector::Free::default(),
            holds_still: false,
            aspect: 1.5,
            settings: Settings::default(),
            links_percent: 100.0,
            show_names: true,
            sight: view::Sight::default(),
            work: work::Work::load(!bench),
            tools: tools::Tools::default(),
            graph_opening: None,
            legends_open: HashSet::new(),
            inspector: inspector::Inspector::default(),
            window: None,
            menu_open: false,
            fewer_when_moving: true,
            detail: Detail::new(),
            moved: None,
            nodes_moved: false,
            wanted: None,
            searched_at: (0.0, [0, 0]),
            turning: false,
            flight: None,
            vsync: true,
            selected: None,
            several: several::Several::default(),
            look_later: false,
            area: None,
            scaled: None,
            container: None,
            hovered_folder: None,
            hovered: None,
            picture: None,
            stale: true,
            picked_at: None,
            frames_ms: VecDeque::new(),
            last_frame: Instant::now(),
            gpu_ms: None,
            bench: bench.then(Bench::new),
            quit_after_bench: bench,
            report: None,
        };
        let wanted = match files.len() {
            0 => planted.map(Source::Generate).or(sample.map(Source::Sample)),
            1 => Some(Source::File(files.remove(0))),
            _ => Some(Source::Versions(files)),
        };
        let is_wanted = wanted.is_some();
        let source = wanted
            .or_else(Self::last_session)
            .unwrap_or_else(|| Source::Sample(Sample::default()));
        app.start_loading(&cc.egui_ctx, source);
        if !bench {
            if is_wanted {
                app.set_session_aside();
            }
            app.list_sessions();
        }
        Ok(app)
    }

    /// Whether to hold off starting anything new.
    fn busy(&self) -> bool {
        self.loading.is_some() || self.saving.is_some() || self.bench.is_some()
    }

    /// Start opening a network in the background.
    fn start_loading(&mut self, ctx: &egui::Context, source: Source) {
        self.error = None;
        self.message = None;
        // Only counts if it goes wrong, and is about the same network then.
        let is_again = matches!(source, Source::Again(_));
        self.history_refused = is_again;
        self.opening = match &source {
            Source::File(path) | Source::Table(path, _) | Source::Repository(path) => {
                Some(path.clone())
            }
            _ => None,
        };
        self.session.opening = match &source {
            Source::Kept(path, _) => Some(path.clone()),
            _ => None,
        };
        self.loading = Some(Job::start(ctx, move || {
            Dataset::load(&source).map_err(|e| match &source {
                Source::Kept(..) => format!("Can't open that session: {e}"),
                Source::File(path) | Source::Table(path, _) => {
                    format!("Can't open {}: {e}", path.display())
                }
                Source::Repository(path) => {
                    format!("Can't read the folder {}: {e}", path.display())
                }
                Source::Again(again) => {
                    format!("Can't read the folder {}: {e}", again.folder.display())
                }
                Source::Git(path, _) => {
                    format!("Can't read the history of {}: {e}", path.display())
                }
                Source::Versions(_) => format!("Can't open those files: {e}"),
                Source::Generate(_) => format!("Can't generate that: {e}"),
                Source::Sample(_) => format!("Can't make up a sample: {e}"),
                Source::SolarSystem => format!("Can't open the solar system: {e}"),
                Source::GlobalTrade => format!("Can't open the trade network: {e}"),
            })
        }));
    }

    /// Open one file, or several as versions of one network.
    fn open(&mut self, ctx: &egui::Context, mut paths: Vec<PathBuf>) {
        match paths.len() {
            0 => {}
            1 if paths[0].extension().is_some_and(|e| e == graphs::GRAPH) => {
                self.open_graph(&paths[0]);
            }
            1 => self.load(ctx, Source::File(paths.remove(0))),
            _ => self.load(ctx, Source::Versions(paths)),
        }
    }

    /// Ask for files to open.
    fn choose_file(&mut self, ctx: &egui::Context) {
        let kinds = [&[PROJECT], &da_io::KINDS[..]].concat();
        let chosen = rfd::FileDialog::new()
            .add_filter("Networks", &kinds)
            .pick_files();
        if let Some(paths) = chosen {
            self.open(ctx, paths);
        }
    }

    /// Ask for a folder to open.
    fn choose_folder(&mut self, ctx: &egui::Context) {
        if let Some(path) = rfd::FileDialog::new().pick_folder() {
            self.load(ctx, Source::Repository(path));
        }
    }

    /// Save to the project's own file. Without one yet, or if `elsewhere`, ask
    /// where first.
    fn save(&mut self, ctx: &egui::Context, elsewhere: bool) {
        let Some(d) = &self.dataset else { return };
        let path = match &d.saved_at {
            Some(path) if !elsewhere => path.clone(),
            _ => {
                let chosen = rfd::FileDialog::new()
                    .add_filter("Project", &[PROJECT])
                    .set_file_name(format!("{}.{PROJECT}", d.title))
                    .save_file();
                let Some(path) = chosen else { return };
                path
            }
        };
        let (as_saved, positions) = (d.as_saved(), d.places.clone());
        let repository = d.files.as_ref().map(|f| f.repository.clone());
        let view = self.view_to_save();
        self.unsaved.saving = self.worth_keeping();
        self.error = None;
        self.message = None;
        self.saving = Some(Job::start(ctx, move || {
            let (network, history) = as_saved();
            let (history, repository) = (history.as_deref(), repository.as_deref());
            da_io::project::save(&path, &network, &positions, &view, history, repository)
                .map_err(|e| format!("Can't save {}: {e}", path.display()))?;
            Ok(path)
        }));
    }

    /// How things are being looked at, as words for the project file.
    fn view_to_save(&self) -> BTreeMap<String, String> {
        // Where it's going, if it's on its way.
        let mut c = self.camera;
        if let Some((focus, distance)) = self.glide {
            (c.focus, c.distance) = (focus, distance);
        }
        let numbers = [c.focus.x, c.focus.y, c.focus.z, c.yaw, c.pitch, c.distance];
        let mut view = BTreeMap::new();
        let mut put = |name: &str, value: String| {
            view.insert(name.to_string(), value);
        };
        put("camera", numbers.map(|v| v.to_string()).join(" "));
        put("links percent", self.links_percent.to_string());
        put("link opacity", self.settings.link_opacity.to_string());
        put("link width", self.settings.link_width.to_string());
        put("node size", self.settings.node_scale.to_string());
        put("names", self.show_names.to_string());
        if let Some(d) = &self.dataset {
            if let Some(n) = self.selected {
                put("selected", d.network.names[n as usize].clone());
            }
            if !self.several.nodes.is_empty() {
                // Names could have anything in them, so by their places in the file.
                let places = self.several.nodes.iter().map(u32::to_string);
                put("selected nodes", places.collect::<Vec<_>>().join(" "));
            }
            if let Some(c) = &self.container {
                put("selected folder", d.folders()[c.folder].path.clone());
            }
            d.pins.save(&d.network, d.folders(), &mut put);
            self.tools.save(&mut put);
            self.resting.save(&mut put);
            if let Some(v) = &d.versions {
                put("version", v.now.to_string());
                if let Some(c) = &v.compared {
                    put("compare with", c.base.to_string());
                }
            }
            if let Some(groups) = &d.groups {
                groups.save(&d.network, &mut put);
            }
            if let Some(keys) = &d.keys {
                keys.save(&d.network, &mut put);
            }
            if let Some(odd) = &d.oddities {
                odd.save(&d.network, &mut put);
            }
            if let Some(layering) = &d.layering {
                layering.save(&d.network, &mut put);
            }
            self.matching.save(&mut put);
            values::save(&d.extracted, &mut put);
            if d.names_are != "name" {
                put(NAMES_ARE, d.names_are.clone());
            }
            put(UNDIRECTED, d.own.undirected.to_string());
            put("hide unlinked", d.hides_unlinked().to_string());
            put("arrangement", d.arrangement.word().into());
            d.scale.save(&mut put);
            if d.arrangement == Arrangement::Axes {
                for (name, along) in ["axis x", "axis y", "axis z"].iter().zip(d.along) {
                    put(name, d.write_along(along));
                }
            }
            looks::save_globe(d.globe.as_ref(), &mut put);
            put("spread", d.spread.to_string());
            if let Some(t) = &self.timeline {
                put("time", d.network.columns[t.column].name.clone());
                put("time at", t.at.to_string());
                put("time width", t.width.to_string());
                put("time builds up", t.building.to_string());
            }
            if let Some(ColorBy::Column(name)) = &self.color_before {
                put("color by", name.clone());
            }
        }
        view
    }

    /// Look at things the way the project file says. Anything missing or
    /// senseless is left as it is.
    fn restore_view(&mut self, view: &BTreeMap<String, String>) {
        let number = |name: &str, low: f32, high: f32| {
            let value: f32 = view.get(name)?.parse().ok()?;
            value.is_finite().then(|| value.clamp(low, high))
        };
        let s = &mut self.settings;
        self.links_percent = number("links percent", 0.0, 100.0).unwrap_or(100.0);
        s.link_opacity = number("link opacity", 0.0, 1.0).unwrap_or(s.link_opacity);
        s.link_width = number("link width", 0.5, 4.0).unwrap_or(s.link_width);
        s.node_scale = number("node size", 0.2, 5.0).unwrap_or(s.node_scale);
        self.show_names = view.get("names").map_or(self.show_names, |v| v != "false");
        if let Some(camera) = view.get("camera").and_then(|text| read_camera(text)) {
            self.camera = camera;
            self.glide = None;
            self.turn = None;
            self.following = false;
        }
        let time = view.get("time").and_then(|name| {
            let columns = &self.dataset.as_ref()?.network.columns;
            columns.iter().position(|c| c.name == *name)
        });
        if time.is_some() {
            self.set_time(time);
        }
        if let Some(t) = &mut self.timeline {
            let number = |name: &str| view.get(name)?.parse().ok().filter(|v: &f64| v.is_finite());
            if let Some(width) = number("time width") {
                t.width = width.clamp(*t.widths().start(), *t.widths().end());
            }
            t.go_to(number("time at").unwrap_or(t.at));
            t.building = view.get("time builds up").is_none_or(|v| v != "false");
            self.recolor();
        }
        self.matching.restore(view);
        let selected = view.get("selected").and_then(|name| {
            let names = &self.dataset.as_ref()?.network.names;
            Some(names.iter().position(|n| n == name)? as u32)
        });
        let folder = view.get("selected folder").and_then(|path| {
            let files = self.dataset.as_ref()?.files.as_ref()?;
            files.folder_named(path)
        });
        let selected = selected.map(Spot::Node).or(folder.map(Spot::Folder));
        self.choose(selected);
        if let Some(text) = view.get("selected nodes") {
            let count = self.dataset.as_ref().map_or(0, |d| d.network.names.len());
            let nodes = text.split(' ').filter_map(|n| n.parse().ok());
            self.choose_nodes(nodes.filter(|&n: &u32| (n as usize) < count).collect());
        }
        if self.has_selection() && !view.contains_key("camera") {
            self.look_at_selection();
        }
    }

    /// Take in whatever the background threads have finished.
    fn receive(&mut self, ctx: &egui::Context) {
        if let Some(result) = self.loading.as_ref().and_then(Job::poll) {
            self.loading = None;
            let opening = self.opening.take();
            let kept = self.session.opening.take();
            let result = result.and_then(|d| {
                let is_again = d.is_again;
                self.show(ctx, d)?;
                if !is_again {
                    self.session.ours = kept.clone().map(Kept::new);
                }
                Ok(())
            });
            match (result, opening) {
                (Err(e), _) => match kept.filter(|_| self.dataset.is_none()) {
                    Some(file) => self.give_up_on_session(ctx, &file, &e),
                    None => self.error = Some(e),
                },
                // A measurement isn't somebody's work to come back to.
                (Ok(()), Some(path)) if !self.quit_after_bench => self.recent.add(&path),
                _ => {}
            }
            if self.quit_after_bench && self.dataset.is_none() {
                let error = self.error.as_deref().unwrap_or("no network");
                eprintln!("can't measure: {error}");
                std::process::exit(1);
            }
        }
        if let Some(result) = self.saving.as_ref().and_then(Job::poll) {
            self.saving = None;
            match result {
                Ok(path) => {
                    self.message = Some(format!("Saved {}", path.display()));
                    self.recent.add(&path);
                    if let Some(d) = &mut self.dataset {
                        d.title = path
                            .file_stem()
                            .map_or(String::new(), |s| s.to_string_lossy().into_owned());
                        if let Some(folder) = d.files.as_ref().and_then(|f| f.source.as_ref()) {
                            sources::remember(&path, folder);
                        }
                        d.saved_at = Some(path);
                    }
                    let saved = std::mem::take(&mut self.unsaved.saving);
                    self.count_as_saved(saved);
                    self.leave(ctx);
                }
                Err(e) => self.error = Some(e),
            }
        }
        if let Some(news) = self.layout.as_ref().map(LayoutJob::poll) {
            if news.finished {
                self.layout = None;
            }
            if let (Some(mut places), Some(d)) = (news.places, &self.dataset) {
                if d.arrangement == Arrangement::Axes {
                    places = d.along_axes(places);
                }
                self.move_nodes(places);
            }
        }
    }

    /// Replace what's in the window with another network.
    fn show(&mut self, ctx: &egui::Context, dataset: Dataset) -> Result<(), String> {
        // Until the tools are worked out, before anything is drawn.
        self.paint = Paint::default();
        let mut table = Table::new(&dataset.network, !dataset.has_direction());
        table.absent.clone_from(&dataset.absent);
        table.names_title.clone_from(&dataset.names_are);
        table.update(&dataset.network);
        self.renderer.set_network(
            &self.gpu.device,
            &dataset.positions,
            &styles(&dataset, &self.paint, &table, None, &[]),
            &dataset.links_to_draw(),
        )?;
        // Replacing a running layout also stops it.
        self.layout = None;
        if dataset.needs_layout {
            self.layout = Some(LayoutJob::start(
                ctx,
                dataset.network_for_places(),
                [true; 3],
                false,
            ));
        } else if dataset.arrangement == Arrangement::Globe {
            self.camera.face(dataset.center);
        }
        self.table = Some(table);
        self.timeline = None;
        self.moving = None;
        self.link_places = None;
        self.settings.link_opacity = dataset.link_opacity();
        self.selected = None;
        self.several = several::Several::default();
        self.look_later = false;
        self.area = None;
        self.container = None;
        self.hovered = None;
        self.hovered_folder = None;
        self.sight.forget();
        self.picked_at = None;
        self.stale = true;
        let view = dataset.view.clone();
        self.matching = matching::Matching::new(&dataset);
        self.removed = removing::Removed::default();
        if !dataset.is_again {
            self.tools = tools::Tools::restore(&view);
            self.graph_opening = None;
            self.legends_open.clear();
            self.dress(&dataset);
            self.history_refused = false;
            if dataset.files.is_some() {
                self.tools.have_folders(&view);
            }
        }
        self.tools.offers = histories::offers(&dataset);
        self.linking = linkers::Linking::default();
        self.finding.stop();
        self.analyses = analyses::Analyses::default();
        self.searching = searching::Searching::default();
        self.commits_with = None;
        self.hidden_pairs = None;
        self.odd_by = dataset.oddities.as_ref().map(|o| o.by);
        self.links_reversed = dataset.layering.as_ref().is_some_and(|l| l.reversed);
        self.communities_detail = dataset.groups.as_ref().map_or(1.0, |g| g.search.detail);
        let is_new = !view.contains_key(tools::HAS_APPEARANCE);
        if is_new && dataset.in_git.is_some() && dataset.versions.is_some() {
            // It says where they're from.
            let step = da_analysis::filter::Step::History(histories::GIT.into());
            self.tools.add_first(step);
            self.tools.settle();
        }
        if dataset.several_versions().is_some() {
            // That's where to go through them.
            self.tools.add_timeline();
            self.tools.make_room(&da_analysis::filter::Step::Timeline);
            self.tools.settle();
        }
        let is_again = dataset.is_again;
        self.dataset = Some(dataset);
        if is_again && !self.following {
            // The same file, read another way.
            self.look_at_selection();
        } else {
            self.jump_to_fit();
        }
        self.restore_view(&view);
        if let Some(now) = self.looks().filter(|_| !is_again) {
            self.resting = switching::Resting::read(&view, now);
        }
        if !is_again {
            self.start_noticing();
        }
        Ok(())
    }

    /// Have tools say how nodes look, for data and projects that don't have such tools.
    fn dress(&mut self, dataset: &Dataset) {
        let view = &dataset.view;
        let named = |setting: &str| {
            let name = view.get(setting)?;
            let mut columns = dataset.network.columns.iter();
            columns.any(|c| c.name == *name).then(|| name.clone())
        };
        let by_name = named("color by").map(ColorBy::Column);
        let is_compared = dataset.compared().is_some();
        if view.contains_key(tools::HAS_APPEARANCE) {
            self.color_before = by_name.filter(|_| is_compared);
            return;
        }
        let best = || {
            let groups = best_column(&dataset.network, &dataset.summaries);
            let column = groups.or_else(|| best_measure(&dataset.network, dataset.coordinates))?;
            Some(ColorBy::Column(
                dataset.network.columns[column].name.clone(),
            ))
        };
        let color = by_name.or_else(best).unwrap_or(ColorBy::Nothing);
        self.color_before = is_compared.then(|| color.clone());
        let is_plain = view.get("color by change").is_some_and(|v| v == "false");
        let color = match is_compared && !is_plain {
            true => ColorBy::Change,
            false => color,
        };
        let size = named("size by").map_or(SizeBy::Links, SizeBy::Column);
        self.tools.dress(color, size);
    }

    /// Give the nodes their colors again, after a search or another choice of
    /// column.
    fn recolor(&mut self) {
        if let (Some(d), Some(table)) = (&self.dataset, &self.table) {
            let time = self.timeline.as_ref();
            let styles = styles(d, &self.paint, table, time, &self.several.nodes);
            self.renderer.restyle_nodes(&self.gpu.queue, &styles);
            self.stale = true;
        }
        // Highlighted links fade with their nodes, and other matches may show now.
        self.connect();
    }

    /// Select a node and highlight its links, or clear the selection.
    fn select(&mut self, node: Option<u32>) {
        self.choose(node.map(Spot::Node));
    }

    /// Whether a node keeps its color: neither a search nor the node graph leaves it
    /// out.
    fn stands_out(&self, node: u32) -> bool {
        self.table.as_ref().is_none_or(|t| t.finds(node))
    }

    /// The color a node has now.
    fn color_of(&self, node: u32) -> [u8; 3] {
        match (&self.dataset, &self.table) {
            (Some(_), Some(table)) => color_of(&self.paint, table, node),
            _ => FADED,
        }
    }

    /// One step of a running measurement.
    fn step_bench(&mut self, ctx: &egui::Context, gpu_ms: Option<f32>) {
        // A layout takes processor time and keeps changing the picture.
        if self.layout.is_some() {
            return;
        }
        let (Some(bench), Some(dataset)) = (&mut self.bench, &self.dataset) else {
            return;
        };
        // Drawing nothing to a hidden or empty view would measure nothing.
        let Some((_, drawn)) = &self.picture else {
            return;
        };
        let focused = ctx.input(|i| i.focused);
        if let Some(stage) = bench.next(gpu_ms, focused, drawn.settings.links_drawn()) {
            self.links_percent = stage.links_percent;
            self.settings.smooth = stage.smooth;
            self.fewer_when_moving = stage.automatic;
            self.turning = true;
            self.glide = None;
            self.turn = None;
            self.free = inspector::Free::default();
            self.camera.aside = 0.0;
            self.holds_still = false;
            self.camera
                .frame(dataset.center, dataset.radius, self.aspect);
            self.camera.distance *= stage.distance;
            return;
        }
        let network = format!(
            "{} nodes, {} links",
            dataset.network.graph.node_count(),
            dataset.draw_links.len()
        );
        let report = bench.report(&self.machine, &network, drawn.size);
        println!("{report}");
        self.report = Some(report);
        self.bench = None;
        self.links_percent = 100.0;
        self.settings.smooth = true;
        self.fewer_when_moving = true;
        self.turning = false;
        self.jump_to_fit();
        if self.quit_after_bench {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    /// Open files dropped on the window, and act on keyboard shortcuts.
    fn shortcuts(&mut self, ctx: &egui::Context) {
        if self.busy() || self.leaving.is_some() {
            return;
        }
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            let files = i.raw.dropped_files.iter();
            files.map(|f| f.path().to_path_buf()).collect()
        });
        if !dropped.is_empty() {
            self.open(ctx, dropped);
            return;
        }
        self.run_shortcuts(ctx);
    }

    /// The table of nodes under the 3D view.
    fn table(&mut self, ui: &mut egui::Ui) {
        let about = self.about_columns();
        let (Some(table), Some(d)) = (&mut self.table, &self.dataset) else {
            return;
        };
        let work = &mut self.work;
        let selected = match self.selected.as_slice() {
            [] => &self.several.nodes[..],
            one => one,
        };
        // Only nodes that aren't faded have a row.
        let paint = &self.paint;
        let color_of = |node: u32| paint.of(node);
        let events = table.show(ui, &d.network, selected, &about, color_of, |ui, more| {
            work.bar(ui, more);
        });
        if events.search_changed {
            self.recolor();
        }
        if let Some(node) = events.go_to {
            self.go_to(node);
        }
        if let Some(node) = events.toggle {
            self.choose_more(&[node]);
        }
        if let Some(nodes) = events.select {
            self.choose_nodes(nodes);
            self.show_inspector();
            self.look_later = true;
        }
    }
}

/// A node's color, unless a search or the node graph fades it.
fn color_of(paint: &Paint, table: &Table, node: u32) -> [u8; 3] {
    match table.finds(node) {
        true => paint.of(node),
        false => FADED,
    }
}

/// How each node looks: its size, its color unless a search fades it, and a mark if
/// it's one of `several` that are selected, which are in order.
fn styles(
    dataset: &Dataset,
    paint: &Paint,
    table: &Table,
    timeline: Option<&Timeline>,
    several: &[u32],
) -> Vec<NodeStyle> {
    let is_shown = |node: u32| dataset.is_shown(node) && timeline.is_none_or(|t| t.shows(node));
    let style = |(node, &radius)| {
        let [r, g, b] = color_of(paint, table, node);
        let alpha = match is_shown(node) {
            // No opacity hides it, and its links with it.
            false => 0,
            true if several.binary_search(&node).is_ok() => MARKED,
            true => 255,
        };
        NodeStyle {
            color: [r, g, b, alpha],
            radius,
        }
    };
    (0u32..).zip(&dataset.radii).map(style).collect()
}

/// Read a camera saved as six numbers.
fn read_camera(text: &str) -> Option<OrbitCamera> {
    let numbers: Vec<f32> = text
        .split(' ')
        .map(|v| v.parse().ok().filter(|v: &f32| v.is_finite()))
        // Rust: collecting `Option`s gives `None` if any of them is.
        .collect::<Option<_>>()?;
    let [x, y, z, yaw, pitch, distance] = numbers[..] else {
        return None;
    };
    (distance > 0.0 && pitch.abs() < 1.6).then_some(OrbitCamera {
        focus: Vec3::new(x, y, z),
        yaw,
        pitch,
        distance,
        ..Default::default()
    })
}

/// egui's own fonts, with the fixed-width one used for all text.
fn monospaced() -> egui::FontDefinitions {
    let mut fonts = egui::FontDefinitions::default();
    let fixed = fonts.families[&egui::FontFamily::Monospace].clone();
    fonts.families.insert(egui::FontFamily::Proportional, fixed);
    fonts
}

impl eframe::App for App {
    fn raw_input_hook(&mut self, _ctx: &egui::Context, input: &mut egui::RawInput) {
        self.take_flight_input(input);
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let now = Instant::now();
        let dt = (now - self.last_frame).as_secs_f32();
        self.last_frame = now;
        if self.frames_ms.len() == 60 {
            self.frames_ms.pop_front();
        }
        self.frames_ms.push_back(dt * 1e3);

        self.keep_when_closing(&ctx);
        self.receive(&ctx);
        self.receive_links(&ctx);
        self.receive_finding(&ctx);
        self.stop_following(&ctx);
        self.shortcuts(&ctx);
        self.look_when_ready(&ctx);
        self.menu_open = egui::Popup::is_any_open(&ctx);
        self.renderer.update(&self.gpu.device);
        let gpu_ms = self.renderer.take_gpu_ms();
        self.gpu_ms = gpu_ms.or(self.gpu_ms);
        self.step_bench(&ctx, gpu_ms);

        // Measuring a fixed scene runs as fast as it can.
        let full_speed = self.bench.as_ref().is_some_and(|b| !b.is_automatic());
        let mut surface = egui_wgpu::SurfaceConfig::LOW_LATENCY;
        if !self.vsync || full_speed {
            surface.present_mode = wgpu::PresentMode::AutoNoVsync;
        }
        frame.set_wgpu_surface_config(surface);
        if self.turning {
            // After a pause (a hidden window, say) carry on, don't jump.
            self.camera.yaw += TURN_SPEED * dt.min(0.1);
        }
        let played = self.timeline.as_mut().is_some_and(|t| t.step(dt.min(0.1)));
        if played {
            self.recolor();
        }
        let playing = self.step_versions(&ctx, dt.min(0.1));
        if self.step_moving() || played || playing {
            ctx.request_repaint();
        }
        self.step_flight(&ctx, dt.min(0.05));
        // The first frame after a pause is no reason to skip ahead.
        if self.step_glide(dt.min(0.05)) {
            ctx.request_repaint();
        }

        self.update_searches(&ctx);
        self.update_values(&ctx);
        self.drop_findings(&ctx);
        self.update_tools();
        self.refresh_history(&ctx);
        self.refresh_links(&ctx);
        self.refresh_analyses(&ctx);
        self.resume(&ctx);
        self.notice_changes(&ctx);

        // A measurement shows only itself, so that nothing else takes time.
        let measuring = self.bench.is_some();
        if !measuring {
            egui::Panel::top("menus").show(ui, |ui| self.menu_bar(ui));
            egui::Panel::bottom("status").show(ui, |ui| self.status_bar(ui));
        }
        let fills = self.work.shown && self.work.fills && !measuring;
        if self.work.shown && !fills && !measuring {
            self.work_panel(ui);
        }
        if measuring {
            egui::Panel::left("speed")
                .default_size(300.0)
                .show(ui, |ui| self.speed_section(ui));
        }
        if fills {
            egui::CentralPanel::default().show(ui, |ui| self.work_contents(ui));
        } else {
            egui::CentralPanel::no_frame().show(ui, |ui| self.view(ui));
        }

        if !measuring {
            self.open_window(&ctx);
        }
        let mut open = true;
        if let Some(report) = &self.report {
            egui::Window::new("Drawing speed")
                .open(&mut open)
                .show(&ctx, |ui| {
                    ui.monospace(report);
                    if ui.button("Copy").clicked() {
                        ui.ctx().copy_text(report.clone());
                    }
                });
        }
        if !open {
            self.report = None;
        }
        self.ask_to_save(&ctx);
        if self.turning || self.bench.is_some() {
            ctx.request_repaint();
        }
    }

    /// On a Mac, Command+Q gets here without the window being asked to close.
    fn on_exit(&mut self) {
        if let Err(e) = self.keep_session() {
            eprintln!("{e}");
        }
    }
}

/// Lets a side panel scroll down, and sideways when it's narrower than what's in it.
fn scroll_both_ways(ui: &mut egui::Ui, content: impl FnOnce(&mut egui::Ui)) {
    egui::ScrollArea::both()
        // Or the panel would shrink to its contents.
        .auto_shrink(false)
        .show(ui, |ui| {
            // Narrower than this, controls would be squashed.
            ui.set_min_width(280.0);
            content(ui);
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cameras_survive_saving() {
        let camera = OrbitCamera {
            focus: Vec3::new(0.1, -2.5e-7, 3e8),
            yaw: 100.25,
            pitch: -1.54,
            distance: 0.3,
            aside: 0.0,
        };
        let c = camera;
        let text = [c.focus.x, c.focus.y, c.focus.z, c.yaw, c.pitch, c.distance]
            .map(|v| v.to_string())
            .join(" ");
        assert_eq!(read_camera(&text), Some(camera));
        for bad in [
            "",
            "1 2 3",
            "0 0 0 0 0 0",
            "0 0 0 0 9 1",
            "0 0 0 0 NaN 1",
            "a b c d e f",
        ] {
            assert_eq!(read_camera(bad), None, "{bad}");
        }
    }
}
