//! The window: what it remembers, and what happens each frame.
//!
//! - `arrange`: where nodes go, and when they show.
//! - `bars`: how things look, and what's going on.
//! - `boxes`: the node graph, which filters nodes.
//! - `files`: a repository's files, their folders and commits.
//! - `matching`: connecting nodes with similar details.
//! - `menu`: the menus, and every command in them.
//! - `navigate`: where the camera looks.
//! - `panel`: what's in some of the tools, and the selected node.
//! - `rule`: turning what's ticked into links between all nodes.
//! - `tools`: the panel on the left, with one tool at a time.
//! - `view`: the 3D view.

mod analyses;
mod arrange;
mod bars;
mod bottom;
mod boxes;
mod card;
mod communities;
mod compare;
mod container;
mod files;
mod finding;
mod fourth;
mod keys;
mod layers;
mod legend;
mod looks;
mod matching;
mod menu;
mod navigate;
mod odd;
mod panel;
mod pins;
mod rule;
mod searching;
mod several;
mod unsaved;
pub mod values;
mod versions;
mod view;
mod windows;

use std::collections::{BTreeMap, VecDeque};
use std::path::PathBuf;
use std::time::Instant;

use da_core::generate::Planted;
use da_core::repository::Wires;
use da_core::sample::Sample;
use da_render::{FrameInput, MARKED, NetworkRenderer, NodeStyle, OrbitCamera, Settings};
use eframe::{egui, egui_wgpu, wgpu};
use glam::Vec3;

use crate::bench::Bench;
use crate::colour::{Colouring, FADED, best_column};
use crate::dataset::{Arrangement, Dataset, PROJECT, Source, UNDIRECTED};
use crate::detail::Detail;
use crate::jobs::{Job, LayoutJob};
use crate::key_nodes::Measure;
use crate::pins::Spot;
use crate::recent::Recent;
use crate::repository::{Container, Hidden};
use crate::rescue;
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
    /// Pins were put aside last time, and wait for an answer.
    offering: bool,
    layout: Option<LayoutJob>,
    /// The last thing that went wrong.
    error: Option<String>,
    /// The last thing that went right.
    message: Option<String>,

    dataset: Option<Dataset>,
    table: Option<Table>,
    colouring: Colouring,
    /// The column used as time, if one is.
    timeline: Option<Timeline>,
    /// Which details connect the selected node to others.
    matching: matching::Matching,
    /// Links for everyone, being worked out.
    rule: rule::Rule,
    /// An analysis going on in the background.
    finding: finding::Finding,
    /// The tools in the node graph, and which nodes each works on.
    analyses: analyses::Analyses,
    /// The files, for boxes that look inside them.
    searching: searching::Searching,
    /// How fine the communities to look for are.
    communities_detail: f64,
    /// Which list of key nodes is showing.
    key_list: keys::List,
    /// Which list of differences is shown.
    compare_list: compare::List,
    /// The column nodes were coloured by before comparing versions.
    colour_before: Option<usize>,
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
    /// The view is as [`Self::fit`] left it, so it follows a running layout.
    following: bool,
    /// Bring a selected node's connections into view.
    auto_frame: bool,
    /// The part of the 3D view that the card leaves free.
    free: card::Free,
    /// Width over height of the 3D view.
    aspect: f32,
    settings: Settings,
    links_percent: f32,
    show_names: bool,
    /// Which nodes nothing covers, and where their names are.
    sight: view::Sight,
    bottom: bottom::Bottom,
    boxes: boxes::Boxes,
    /// The legend shows every colour, not only the main ones.
    legend_open: bool,
    card: card::Card,
    /// Show files and folders on the left, if there are any.
    show_files: bool,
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
    vsync: bool,
    selected: Option<u32>,
    /// Nodes selected together, instead of a single one.
    several: several::Several,
    /// Look at the selection once no more is being added to it.
    look_later: bool,
    /// Where dragging a box around nodes began, while that's going on.
    boxing: Option<egui::Pos2>,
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

/// Where a project says what names are called, if that's not just "name".
const NAMES_ARE: &str = "names are";

impl App {
    /// Open with a file or a generated network, and measure drawing speed if
    /// asked.
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        mut files: Vec<PathBuf>,
        sample: Sample,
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
            sample: sample.clone(),
            loading: None,
            opening: None,
            recent: Recent::load(),
            saving: None,
            unsaved: unsaved::Unsaved::default(),
            leaving: None,
            // A measurement has nobody to answer.
            offering: !bench && rescue::file().is_some_and(|f| f.exists()),
            layout: None,
            error: None,
            message: None,
            dataset: None,
            table: None,
            colouring: Colouring::default(),
            timeline: None,
            matching: matching::Matching::default(),
            rule: rule::Rule::default(),
            finding: finding::Finding::default(),
            analyses: analyses::Analyses::default(),
            searching: searching::Searching::default(),
            communities_detail: 1.0,
            key_list: keys::List::Nodes(Measure::Paths),
            compare_list: compare::List::default(),
            colour_before: None,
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
            following: false,
            auto_frame: true,
            free: card::Free::default(),
            aspect: 1.5,
            settings: Settings::default(),
            links_percent: 100.0,
            show_names: true,
            sight: view::Sight::default(),
            bottom: bottom::Bottom {
                shown: !bench,
                tab: bottom::Tab::default(),
                fills: false,
            },
            boxes: boxes::Boxes::default(),
            legend_open: false,
            card: card::Card::default(),
            show_files: true,
            window: None,
            menu_open: false,
            fewer_when_moving: true,
            detail: Detail::new(),
            moved: None,
            nodes_moved: false,
            wanted: None,
            searched_at: (0.0, [0, 0]),
            turning: false,
            vsync: true,
            selected: None,
            several: several::Several::default(),
            look_later: false,
            boxing: None,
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
        let source = match files.len() {
            0 => planted.map_or(Source::Sample(sample), Source::Generate),
            1 => Source::File(files.remove(0)),
            _ => Source::Versions(files),
        };
        app.start_loading(&cc.egui_ctx, source);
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
        self.opening = match &source {
            Source::File(path) | Source::Table(path, _) | Source::Repository(path) => {
                Some(path.clone())
            }
            _ => None,
        };
        self.loading = Some(Job::start(ctx, move || {
            Dataset::load(&source).map_err(|e| match &source {
                Source::File(path) | Source::Table(path, _) | Source::Rescued(path) => {
                    format!("Can't open {}: {e}", path.display())
                }
                Source::Repository(path) => {
                    format!("Can't read the folder {}: {e}", path.display())
                }
                Source::Git(path, _) => {
                    format!("Can't read the history of {}: {e}", path.display())
                }
                Source::Versions(_) => format!("Can't open those files: {e}"),
                Source::Generate(_) => format!("Can't generate that: {e}"),
                Source::Sample(_) => format!("Can't make up a sample: {e}"),
                Source::SolarSystem => format!("Can't open the solar system: {e}"),
            })
        }));
    }

    /// Open one file, or several as versions of one network.
    fn open(&mut self, ctx: &egui::Context, mut paths: Vec<PathBuf>) {
        match paths.len() {
            0 => {}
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
        let (network, positions) = (d.network.clone(), d.places.clone());
        let history = d.versions.as_ref().map(|v| v.history.clone());
        let repository = d.files.as_ref().map(|f| f.repository.clone());
        let view = self.view_to_save();
        self.unsaved.saving = self.worth_keeping();
        self.error = None;
        self.message = None;
        self.saving = Some(Job::start(ctx, move || {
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
        put("frame selection", self.auto_frame.to_string());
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
            self.boxes.save(&mut put);
            if let Some(v) = &d.versions {
                put("version", v.now.to_string());
                if let Some(c) = &v.compared {
                    put("compare with", c.base.to_string());
                    put("colour by change", self.colouring.by_change.to_string());
                }
            }
            if let Some(rule) = &d.rule {
                put("rule links from", rule.from.to_string());
                put("rule", rule.text.clone());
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
            if let Some(column) = d.size_by {
                put("size by", d.network.columns[column].name.clone());
            }
            self.matching.save(&mut put);
            values::save(&d.extracted, &mut put);
            if let Some(table) = self.table.as_ref().filter(|t| t.names_title != "name") {
                put(NAMES_ARE, table.names_title.clone());
            }
            put(UNDIRECTED, d.undirected.to_string());
            put("hide unlinked", d.hides_unlinked().to_string());
            if let Some(files) = &d.files {
                let wires = match files.wires {
                    Wires::Imports => "imports",
                    Wires::Together => "together",
                };
                put("wires", wires.into());
            }
            put("arrangement", d.arrangement.word().into());
            if d.arrangement == Arrangement::Axes {
                for (name, along) in ["axis x", "axis y", "axis z"].iter().zip(d.along) {
                    put(name, d.write_along(along));
                }
                put("spread", d.spread.to_string());
            }
            if let Some(t) = &self.timeline {
                put("time", d.network.columns[t.column].name.clone());
                put("time at", t.at.to_string());
                put("time width", t.width.to_string());
                put("time builds up", t.building.to_string());
            }
            let column = match self.colouring.by_change {
                true => self.colour_before,
                false => self.colouring.column,
            };
            if let Some(c) = column {
                put("colour by", d.network.columns[c].name.clone());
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
        let ticked = |name: &str, now: bool| view.get(name).map_or(now, |v| v != "false");
        self.show_names = ticked("names", self.show_names);
        self.auto_frame = ticked("frame selection", self.auto_frame);
        if let Some(camera) = view.get("camera").and_then(|text| read_camera(text)) {
            self.camera = camera;
            self.glide = None;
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
            self.recolour();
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
            match (result.and_then(|d| self.show(ctx, d)), opening) {
                (Err(e), _) => self.error = Some(e),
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
        let colour_by = dataset
            .view
            .get("colour by")
            .and_then(|name| dataset.network.columns.iter().position(|c| c.name == *name))
            .or_else(|| best_column(&dataset.network, &dataset.summaries));
        self.colour_before = colour_by;
        let is_plain = (dataset.view.get("colour by change")).is_some_and(|v| v == "false");
        let colouring = match dataset.compared() {
            Some(_) if !is_plain => dataset.colouring_by_change(),
            _ => dataset.colouring(colour_by),
        };
        let mut table = Table::new(
            &dataset.network,
            dataset.rule.is_some() || !dataset.has_direction(),
        );
        table.absent.clone_from(&dataset.absent);
        if let Some(title) = dataset.view.get(NAMES_ARE) {
            table.names_title.clone_from(title);
        }
        table.update(&dataset.network);
        self.renderer.set_network(
            &self.gpu.device,
            &dataset.positions,
            &styles(&dataset, &colouring, &table, None, &[]),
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
            self.camera.face(dataset.centre);
        }
        self.colouring = colouring;
        self.table = Some(table);
        self.timeline = None;
        self.moving = None;
        self.link_places = None;
        self.settings.link_opacity = dataset.link_opacity();
        self.selected = None;
        self.several = several::Several::default();
        self.look_later = false;
        self.boxing = None;
        self.container = None;
        self.hovered = None;
        self.hovered_folder = None;
        self.sight.forget();
        self.picked_at = None;
        self.stale = true;
        let view = dataset.view.clone();
        self.matching = matching::Matching::new(&dataset);
        self.boxes = boxes::Boxes::restore(&view);
        self.forget_rule();
        self.finding.stop();
        self.analyses = analyses::Analyses::default();
        self.searching = searching::Searching::default();
        self.commits_with = None;
        self.hidden_pairs = None;
        self.odd_by = dataset.oddities.as_ref().map(|o| o.by);
        self.links_reversed = dataset.layering.as_ref().is_some_and(|l| l.reversed);
        self.communities_detail = dataset.groups.as_ref().map_or(1.0, |g| g.search.detail);
        if dataset.several_versions().is_some() {
            // That's where to go through them.
            self.boxes.add_fourth_axis();
            self.boxes.make_room(&da_analysis::filter::Step::FourthAxis);
            self.boxes.settle();
        }
        self.dataset = Some(dataset);
        self.jump_to_fit();
        self.restore_view(&view);
        self.start_noticing();
        Ok(())
    }

    /// Give the nodes their colours again, after a search or another choice of
    /// column.
    fn recolour(&mut self) {
        if let (Some(d), Some(table)) = (&self.dataset, &self.table) {
            let time = self.timeline.as_ref();
            let styles = styles(d, &self.colouring, table, time, &self.several.nodes);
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

    /// Whether a node keeps its colour: neither a search nor the node graph leaves it
    /// out.
    fn stands_out(&self, node: u32) -> bool {
        self.table.as_ref().is_none_or(|t| t.finds(node))
    }

    /// The colour a node has now.
    fn colour_of(&self, node: u32) -> [u8; 3] {
        match (&self.dataset, &self.table) {
            (Some(d), Some(table)) => colour_of(d, &self.colouring, table, node),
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
            self.free = card::Free::default();
            self.camera.aside = 0.0;
            self.camera
                .frame(dataset.centre, dataset.radius, self.aspect);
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
        if self.busy() || self.leaving.is_some() || self.offering {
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
        let (Some(table), Some(d)) = (&mut self.table, &self.dataset) else {
            return;
        };
        let tabs = |ui: &mut egui::Ui| self.bottom.tabs(ui);
        let selected = match self.selected.as_slice() {
            [] => &self.several.nodes[..],
            one => one,
        };
        let events = table.show(ui, &d.network, selected, tabs);
        if events.search_changed {
            self.recolour();
        }
        if let Some(node) = events.go_to {
            self.go_to(node);
        }
        if let Some(node) = events.toggle {
            self.choose_more(&[node]);
        }
        if let Some(nodes) = events.select {
            self.choose_nodes(nodes);
            self.look_later = true;
        }
    }
}

/// A node's colour, unless a search or the node graph fades it.
fn colour_of(dataset: &Dataset, colouring: &Colouring, table: &Table, node: u32) -> [u8; 3] {
    let given = dataset.effect.colours.get(node as usize).copied().flatten();
    match table.finds(node) {
        true => given.unwrap_or_else(|| colouring.of(node)),
        false => FADED,
    }
}

/// How each node looks: its size, its colour unless a search fades it, and a mark if
/// it's one of `several` that are selected, which are in order.
fn styles(
    dataset: &Dataset,
    colouring: &Colouring,
    table: &Table,
    timeline: Option<&Timeline>,
    several: &[u32],
) -> Vec<NodeStyle> {
    let is_shown = |node: u32| dataset.is_shown(node) && timeline.is_none_or(|t| t.shows(node));
    let style = |(node, &radius)| {
        let [r, g, b] = colour_of(dataset, colouring, table, node);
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
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let now = Instant::now();
        let dt = (now - self.last_frame).as_secs_f32();
        self.last_frame = now;
        if self.frames_ms.len() == 60 {
            self.frames_ms.pop_front();
        }
        self.frames_ms.push_back(dt * 1e3);

        self.guard_closing(&ctx);
        self.receive(&ctx);
        self.receive_rule(&ctx);
        self.receive_finding(&ctx);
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
            self.recolour();
        }
        let playing = self.step_versions(&ctx, dt.min(0.1));
        if self.step_moving() || played || playing {
            ctx.request_repaint();
        }
        // The first frame after a pause is no reason to skip ahead.
        if self.step_glide(dt.min(0.05)) {
            ctx.request_repaint();
        }

        self.update_searches(&ctx);
        self.update_values(&ctx);
        self.update_boxes();
        self.refresh_analyses(&ctx);
        self.notice_changes(&ctx);

        // A measurement shows only itself, so that nothing else takes time.
        let measuring = self.bench.is_some();
        if !measuring {
            egui::Panel::top("menus").show(ui, |ui| self.menu_bar(ui));
            egui::Panel::bottom("status").show(ui, |ui| self.status_bar(ui));
        }
        // Panels take their room in this order: those at the bottom go first, to be as
        // wide as the window, and the ones at the sides end where they begin.
        let fills = self.bottom.shown && self.bottom.fills && !measuring;
        if self.bottom.shown && !fills && !measuring {
            let id = ui.scope_id().with_salt(egui::IdSalt::new("table"));
            egui::Panel::bottom("table")
                .resizable(true)
                // Room for the search, the headings and a row or two.
                .min_size(100.0)
                .default_size(230.0)
                .show(ui, |ui| {
                    // Panels shrink to what's in them, and there's nothing in this one
                    // while a file opens. Keep the size it was given.
                    ui.set_min_height(ui.available_height());
                    self.bottom_contents(ui);
                });
            split_in_half(&ctx, id);
        }
        if measuring {
            egui::Panel::left("speed")
                .default_size(300.0)
                .show(ui, |ui| self.speed_section(ui));
        } else if self.shows_files() && !fills {
            egui::Panel::left("files")
                .default_size(300.0)
                .show(ui, |ui| {
                    ui.add_space(6.0);
                    let hint = "Close it. View > Files and Folders brings it back.";
                    if panel::closing_title(ui, "Files and Folders", hint) {
                        self.show_files = false;
                    }
                    ui.separator();
                    scroll_both_ways(ui, |ui| self.files_section(ui));
                });
        }
        if fills {
            egui::CentralPanel::default().show(ui, |ui| self.bottom_contents(ui));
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
        self.offer_rescued(&ctx);
        if self.turning || self.bench.is_some() {
            ctx.request_repaint();
        }
    }

    /// On a Mac, Command+Q gets here without the window being asked to close.
    fn on_exit(&mut self) {
        self.rescue_changes();
    }
}

/// Double-clicking the line above the bottom panel puts it halfway up the window.
fn split_in_half(ctx: &egui::Context, panel: egui::Id) {
    // As egui names a panel's edge.
    let line = ctx.read_response(panel.with("__resize"));
    if line.is_some_and(|line| line.double_clicked())
        && let Some(mut state) = egui::PanelState::load(ctx, panel)
    {
        state.outer_rect.min.y = ctx.content_rect().center().y;
        ctx.data_mut(|data| data.insert_persisted(panel, state));
        ctx.request_repaint();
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
