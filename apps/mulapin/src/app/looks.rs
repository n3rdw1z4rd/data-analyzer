//! How everything is arranged and looks. Colors and sizes are kept in their tools, which are
//! about the nodes that come in. The rest are settings that tools in the node graph
//! show and change. The app keeps the settings; the tools are where they're edited.
//! That way an analysis can change them too, and the tools always say what's going on.

use std::collections::{BTreeMap, HashMap, HashSet};

use da_analysis::axes::Part;
use da_analysis::filter::{Analysis, Appearance, ColorBy, SizeBy};
use da_analysis::orbits;
use da_core::Values;
use eframe::egui;
use egui_snarl::NodeId;

use super::App;
use super::analyses::{Choices, Listed, Summary};
use super::details;
use super::files::FolderTool;
use super::legend::Legend;
use super::linkers;
use super::searching::Searching;
use super::switching::Resting;
use super::tools::Pick;
use super::words::with_commas;
use crate::color::COLORS;
use crate::dataset::{Along, Arrangement, Dataset, Source};
use crate::dataset::{LEAST_SIZE, MOST_SIZE};
use crate::scale::{self, Scale};
use crate::timeline::Timeline;

/// What a tool is called that leaves colors or sizes alone.
const AS_IS: &str = "leave as is";
const AS_IS_HINT: &str = "Keeps what a tool before it decided";

/// Settings that are the same for every node. Columns go by name, because their numbers change
/// when results are added or taken out.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Looks {
    arrangement: Arrangement,
    /// What decides x, y and z, as project files say it.
    along: [String; 3],
    pub spread: bool,
    pub scale: Scale,
    pub time: Option<String>,
    percent: f32,
    hide_unlinked: bool,
}

/// What x, y and z are called where settings are written down.
const AXES: [&str; 3] = ["axis x", "axis y", "axis z"];

impl Looks {
    /// Write them down by the names that projects use.
    pub fn save(&self, put: &mut impl FnMut(&str, String)) {
        put("arrangement", self.arrangement.word().into());
        for (name, along) in AXES.iter().zip(&self.along) {
            put(name, along.clone());
        }
        put("spread", self.spread.to_string());
        self.scale.save(put);
        put("links percent", self.percent.to_string());
        put("hide unlinked", self.hide_unlinked.to_string());
        if let Some(time) = &self.time {
            put("time", time.clone());
        }
    }

    /// The settings that were written down. For any that are missing or senseless, it's
    /// those in `now`.
    pub fn read(settings: &BTreeMap<String, String>, now: Self) -> Self {
        let get = |name: &str| settings.get(name);
        let is_on = |name: &str, now: bool| get(name).map_or(now, |v| v == "true");
        let percent = get("links percent").and_then(|v| v.parse().ok());
        let percent = percent.filter(|v: &f32| v.is_finite());
        let [x, y, z] = now.along;
        let axis = |i: usize, now: String| get(AXES[i]).cloned().unwrap_or(now);
        Self {
            arrangement: get("arrangement")
                .and_then(|word| Arrangement::from_word(word))
                .unwrap_or(now.arrangement),
            along: [axis(0, x), axis(1, y), axis(2, z)],
            spread: is_on("spread", now.spread),
            scale: Scale::read(settings).unwrap_or(now.scale),
            time: get("time").cloned(),
            percent: percent.map_or(now.percent, |v| v.clamp(0.0, 100.0)),
            hide_unlinked: is_on("hide unlinked", now.hide_unlinked),
        }
    }

    /// The columns that decide places and time.
    pub fn columns(&self) -> Vec<String> {
        let is_used = self.arrangement == Arrangement::Axes;
        let axes = self.along.iter().filter(|_| is_used);
        // As `Dataset::write_along` puts it.
        let axes = axes.filter_map(|text| text.strip_prefix("column|")?.splitn(3, '|').nth(2));
        axes.map(String::from).chain(self.time.clone()).collect()
    }

    /// The columns that decide places.
    pub fn place_columns(&self) -> Vec<String> {
        self.clone().without_time().columns()
    }

    /// The same without what a Timeline tool decides.
    pub fn without_time(self) -> Self {
        Self { time: None, ..self }
    }

    /// Whether nodes are in the same places.
    pub fn has_same_places(&self, other: &Self) -> bool {
        (self.arrangement, &self.along) == (other.arrangement, &other.along)
    }

    /// The same with nodes in the places of `other`.
    pub fn with_places_of(&self, other: &Self) -> Self {
        Self {
            arrangement: other.arrangement,
            along: other.along.clone(),
            ..self.clone()
        }
    }

    /// Without places that this data has nothing for: nodes stay where they are then.
    pub fn that_fit(mut self, d: &Dataset) -> Self {
        let place = match self.arrangement {
            Arrangement::Links => Some(Place::Links),
            Arrangement::Folders => Some(Place::Folders),
            Arrangement::Globe => Some(Place::Globe),
            Arrangement::Orbits => Some(Place::Orbits),
            Arrangement::Axes | Arrangement::Scattered | Arrangement::Random => None,
        };
        let along = [0, 1, 2].map(|i| d.read_along(&self.along[i]));
        let is_nowhere = self.arrangement == Arrangement::Axes
            && (along == [Along::Flat; 3]
                || along.contains(&Along::Links) && d.draw_links.is_empty());
        if is_nowhere || place.is_some_and(|p| p.suits(d).is_err()) {
            self.arrangement = d.arrangement;
            self.along = d.along.map(|a| d.write_along(a));
        }
        self
    }
}

/// Something a tool asked for that isn't a setting.
#[derive(Clone, Debug)]
pub(super) enum Wish {
    /// Layers, which have to be found first.
    FindLayers,
    /// Use an analysis.
    Run(Analysis),
    /// Stop the analysis that's at work.
    Stop,
    /// Show everything a tool found, beside the graph.
    List(Listed),
    /// Load earlier versions of the file, or the history of a folder.
    /// Read every version of the open file.
    LoadVersions,
    /// Read that history again, after it went wrong.
    TryAgain,
    /// Open something, or read it another way.
    Load(Source),
    /// Play the versions, or pause.
    PlayVersions,
    /// How many seconds playing them takes.
    PlayVersionsIn(f32),
    /// Look at another version.
    GoToVersion(usize),
    /// Compare with a version, or stop comparing.
    CompareWith(Option<usize>),
    /// Ask where the files are.
    ChooseSource,
    /// Select a node and go there.
    GoTo(u32),
    /// See only this, or everything again.
    Pick(Pick),
}

/// The tools' controls, and what was changed with them.
pub(super) struct Controls<'a> {
    pub dataset: &'a Dataset,
    /// Links are being made.
    pub linking: bool,
    /// The history that a tool asks for couldn't be read.
    pub refused: bool,
    pub looks: Looks,
    /// What tools that are off had decided.
    pub resting: Resting,
    pub wish: Option<Wish>,
    /// The folders to choose from, if there are any.
    pub folders: Option<FolderTool>,
    /// How far to scroll them.
    pub scrolled: egui::Vec2,
    /// Where they were drawn, among the tools.
    pub lists: Vec<egui::Rect>,
    /// What the colors of each tool mean, and which tools show all of theirs.
    pub legends: HashMap<NodeId, Legend>,
    pub legends_open: HashSet<NodeId>,
    /// The moment being looked at.
    pub timeline: Option<Timeline>,
    /// The analyses' settings, and what they have to say.
    pub choices: Choices,
    pub summaries: HashMap<Analysis, Summary>,
    /// What was found inside files.
    pub searching: &'a Searching,
    /// Begin typing in the first tool for that.
    pub focus_search: bool,
    /// Whether an analysis can start.
    pub can_run: bool,
    /// Nothing can change while a file is read or written.
    pub busy: bool,
}

/// What the directions are called.
const DIRECTIONS: [&str; 3] = ["x", "y", "z"];

/// Ways to arrange nodes, as the tool lists them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Place {
    Links,
    Folders,
    Globe,
    Layers,
    Orbits,
    Axes,
    Random,
}

impl Place {
    const ALL: [Place; 7] = [
        Place::Links,
        Place::Folders,
        Place::Globe,
        Place::Layers,
        Place::Orbits,
        Place::Axes,
        Place::Random,
    ];

    fn title(self) -> &'static str {
        match self {
            Self::Links => "by links",
            Self::Folders => "by folder",
            Self::Globe => "on a globe",
            Self::Layers => "in layers",
            Self::Orbits => "by orbit",
            Self::Axes => "along axes",
            Self::Random => "at random",
        }
    }

    /// Whether a network can be arranged like this, or why not.
    fn suits(self, d: &Dataset) -> Result<(), &'static str> {
        let (can, or) = match self {
            Self::Links => (!d.draw_links.is_empty(), "There are no links"),
            Self::Layers => (d.directed_links() > 0, "Needs links with a direction"),
            Self::Folders => (d.files.is_some(), "Only for a repository or folder"),
            Self::Globe => (d.coordinates.is_some(), "Needs latitude and longitude"),
            Self::Orbits => (d.has_orbits(), "Only for planets, moons and the like"),
            Self::Axes | Self::Random => (true, ""),
        };
        // Rust: `then_some(()).ok_or(..)` turns a yes or no into a `Result`.
        can.then_some(()).ok_or(or)
    }
}

/// Longitude and latitude along x and y, if they're known.
fn map_along(d: &Dataset) -> Option<[Along; 3]> {
    let column = |column| Along::Column {
        column,
        part: Part::Whole,
        log: false,
    };
    let (latitude, longitude) = d.coordinates?;
    Some([column(longitude), column(latitude), Along::Flat])
}

/// The first few numbers and dates, or anything else if there are none.
fn first_along(d: &Dataset) -> [Along; 3] {
    let columns = || d.network.columns.iter().enumerate();
    let is_text = |values: &Values| matches!(values, Values::Text(_));
    let has_numbers = columns().any(|(_, c)| !is_text(&c.values));
    let mut fitting = columns().filter(|(_, c)| !has_numbers || !is_text(&c.values));
    [(); 3].map(|()| {
        fitting
            .next()
            .map_or(Along::Flat, |(column, _)| Along::Column {
                column,
                part: Part::Whole,
                log: d.suits_log(column),
            })
    })
}

/// What makes height the layer, if layers were found and still hold.
pub(super) fn layers_along(d: &Dataset) -> Option<[Along; 3]> {
    let layering = d.layering.as_ref().filter(|l| !l.outdated)?;
    let layer = Along::Column {
        column: layering.columns[0],
        part: Part::Whole,
        log: false,
    };
    Some([Along::Links, layer, Along::Links])
}

impl Controls<'_> {
    /// Choosing how nodes are arranged, and what decides x, y and z if that's up to details.
    pub fn layout(&mut self, ui: &mut egui::Ui) {
        let d = self.dataset;
        let write = |along: [Along; 3]| along.map(|a| d.write_along(a));
        let layers = layers_along(d).map(write);
        let is_along = |all: &Option<[String; 3]>| Some(&self.looks.along) == all.as_ref();
        let now = match self.looks.arrangement {
            Arrangement::Links => Some(Place::Links),
            Arrangement::Folders => Some(Place::Folders),
            Arrangement::Globe => Some(Place::Globe),
            Arrangement::Orbits => Some(Place::Orbits),
            Arrangement::Axes if is_along(&layers) => Some(Place::Layers),
            Arrangement::Axes => Some(Place::Axes),
            Arrangement::Scattered | Arrangement::Random => Some(Place::Random),
        };
        let mut chosen = None;
        ui.add_enabled_ui(!self.busy, |ui| {
            egui::ComboBox::from_id_salt("layout")
                .selected_text(now.map_or("at random", Place::title))
                .show_ui(ui, |ui| {
                    for place in Place::ALL {
                        let can = place.suits(d);
                        let line = egui::Button::selectable(now == Some(place), place.title());
                        let line = ui.add_enabled(can.is_ok(), line);
                        let line = line.on_disabled_hover_text(can.err().unwrap_or_default());
                        if line.clicked() {
                            chosen = Some(place);
                        }
                    }
                });
        });
        let looks = &mut self.looks;
        match chosen {
            None => {}
            Some(Place::Random) => looks.arrangement = Arrangement::Random,
            Some(Place::Links) => looks.arrangement = Arrangement::Links,
            Some(Place::Folders) => looks.arrangement = Arrangement::Folders,
            Some(Place::Globe) => looks.arrangement = Arrangement::Globe,
            Some(Place::Orbits) => looks.arrangement = Arrangement::Orbits,
            Some(Place::Layers) => match layers {
                Some(along) => (looks.arrangement, looks.along) = (Arrangement::Axes, along),
                None => self.wish = Some(Wish::FindLayers),
            },
            Some(Place::Axes) => {
                // Something to begin with, if nothing was ever chosen.
                let along = [0, 1, 2].map(|i| d.read_along(&looks.along[i]));
                if !along
                    .iter()
                    .any(|a| matches!(a, Along::Column { .. } | Along::Random))
                {
                    looks.along = write(first_along(d));
                }
                looks.arrangement = Arrangement::Axes;
            }
        }
        ui.add_enabled_ui(!self.busy, |ui| axes(ui, d, looks));
    }

    /// Choosing the color and size of the nodes that come in.
    pub fn appearance(&mut self, ui: &mut egui::Ui, node: NodeId, look: &mut Appearance) {
        let d = self.dataset;
        ui.horizontal(|ui| color_choice(ui, d, &mut look.color));
        match &mut look.color {
            ColorBy::Custom(color) => {
                ui.horizontal(|ui| {
                    ui.color_edit_button_srgb(color)
                        .on_hover_text("Click to choose the color");
                });
            }
            _ => self.legend(ui, node, look),
        }
        ui.horizontal(|ui| size_choice(ui, d, &mut look.size));
        if let SizeBy::Custom(size) = &mut look.size {
            let value = egui::DragValue::new(size).range(LEAST_SIZE..=MOST_SIZE);
            ui.add(value.speed(0.02).max_decimals(2))
                .on_hover_text("Drag, or click and type. 1 is the usual size.");
        }
    }

    /// Choosing which links to draw, and whether nodes without any show.
    pub fn links_shown(&mut self, ui: &mut egui::Ui) {
        let d = self.dataset;
        if !d.draw_links.is_empty() {
            ui.horizontal(|ui| {
                ui.label("% of links");
                ui.add(egui::Slider::new(&mut self.looks.percent, 0.0..=100.0).max_decimals(1))
                    .on_hover_text("The strongest links are kept");
            });
        }
        // Only if there are nodes of both kinds.
        if d.unlinked > 0 && !d.draw_links.is_empty() {
            let title = format!("hide {} without links", with_commas(d.unlinked as u64));
            let hide = egui::Checkbox::new(&mut self.looks.hide_unlinked, title);
            ui.add_enabled(!self.busy, hide)
                .on_hover_text("Also keeps them out of the way when arranging by links");
        }
    }
}

impl Looks {
    /// The same without what a Layout tool decides.
    pub fn without_layout(&self) -> Self {
        Self {
            arrangement: Arrangement::Random,
            scale: Scale::default(),
            ..self.clone()
        }
    }
}

impl App {
    /// The settings as they are now.
    pub(super) fn looks(&self) -> Option<Looks> {
        let d = self.dataset.as_ref()?;
        let name = |column: usize| d.network.columns[column].name.clone();
        Some(Looks {
            arrangement: d.arrangement,
            along: d.along.map(|along| d.write_along(along)),
            spread: d.spread,
            scale: d.scale,
            time: self.timeline.as_ref().map(|t| name(t.column)),
            percent: self.links_percent,
            hide_unlinked: d.hides_unlinked(),
        })
    }

    /// Make the settings like this, doing only what's needed for that. Anything that
    /// isn't there anymore is left alone.
    pub(super) fn apply_looks(&mut self, ctx: &egui::Context, new: &Looks, undoing: bool) {
        let Some(now) = self.looks() else { return };
        self.links_percent = new.percent;
        if new.hide_unlinked != now.hide_unlinked {
            self.hide_unlinked(ctx, new.hide_unlinked);
        }
        self.set_scale(new.scale);
        let Some(d) = &mut self.dataset else { return };
        d.spread = new.spread;
        let is_moved = new.arrangement != now.arrangement
            || (new.arrangement == Arrangement::Axes && new.along != now.along)
            || (can_overlap(new.arrangement) && new.spread != now.spread);
        if is_moved {
            let along = [0, 1, 2].map(|i| d.read_along(&new.along[i]));
            // Halfway through a layout they'd be no use.
            if now.arrangement == Arrangement::Links {
                let is_done = self.layout.is_none();
                self.link_places = is_done.then(|| d.places.clone());
            }
            match new.arrangement {
                Arrangement::Links if undoing => self.back_to_links(ctx),
                Arrangement::Links => self.arrange_by_links(ctx),
                Arrangement::Folders if d.files.is_some() => self.arrange_in_folders(),
                Arrangement::Folders => {}
                Arrangement::Globe => self.arrange_on_globe(),
                Arrangement::Orbits => self.arrange_on_orbits(),
                Arrangement::Scattered => self.scatter(),
                Arrangement::Random => self.arrange_at_random(),
                Arrangement::Axes => self.arrange_on_axes(ctx, along),
            }
        }
        if new.time != now.time {
            let kept = self.removed.timeline.take_if(|_| undoing);
            match &new.time {
                None => self.set_time(None),
                // As it was, with the same slice.
                Some(name) if kept.as_ref().is_some_and(|(kept, _)| kept == name) => {
                    let column = self.column_named(name);
                    self.timeline = kept.zip(column).map(|((_, mut t), column)| {
                        t.column = column;
                        t.playing = false;
                        t
                    });
                    self.recolor();
                }
                Some(name) => {
                    if let Some(column) = self.column_named(name) {
                        self.set_time(Some(column));
                    }
                }
            }
        }
    }

    pub(super) fn column_named(&self, name: &str) -> Option<usize> {
        let columns = &self.dataset.as_ref()?.network.columns;
        columns.iter().position(|c| c.name == name)
    }

    /// Do what a tool asked for.
    pub(super) fn grant(&mut self, ctx: &egui::Context, wish: Wish) {
        match wish {
            Wish::FindLayers => {
                self.analyses.wants_layers = true;
                self.ask_for(Analysis::Dependencies);
            }
            Wish::Run(analysis) => self.ask_for(analysis),
            Wish::Stop => self.stop_analysis(),
            Wish::List(listed) => {
                let is_open = self.analyses.listed == Some(listed);
                self.analyses.listed = (!is_open).then_some(listed);
            }
            Wish::LoadVersions => self.load_versions(ctx),
            Wish::TryAgain => self.history_refused = false,
            Wish::Load(source) => self.load(ctx, source),
            Wish::PlayVersions => self.play_versions(),
            Wish::PlayVersionsIn(seconds) => {
                if let Some(v) = self.dataset.as_mut().and_then(|d| d.versions.as_mut()) {
                    v.duration = seconds;
                }
            }
            Wish::GoToVersion(version) => self.choose_version(version),
            Wish::CompareWith(base) => self.compare_with(base),
            Wish::ChooseSource => self.choose_source(),
            Wish::GoTo(node) => self.go_to(node),
            Wish::Pick(pick) => self.tools.pick(&pick),
        }
    }
}

/// What decides the nodes' colors.
fn color_choice(ui: &mut egui::Ui, d: &Dataset, chosen: &mut ColorBy) {
    let shown = match chosen {
        ColorBy::Same => AS_IS,
        ColorBy::Nothing => "nothing",
        ColorBy::Change => "what's different",
        ColorBy::Links => "links",
        ColorBy::Column(name) => name,
        ColorBy::Custom(_) => "custom color",
    };
    ui.label("Color by");
    egui::ComboBox::from_id_salt("color by")
        .selected_text(shown.to_string())
        .show_ui(ui, |ui| {
            ui.selectable_value(chosen, ColorBy::Same, AS_IS)
                .on_hover_text(AS_IS_HINT);
            ui.selectable_value(chosen, ColorBy::Nothing, "nothing");
            let is_custom = matches!(chosen, ColorBy::Custom(_));
            if ui.selectable_label(is_custom, "custom color").clicked() && !is_custom {
                *chosen = ColorBy::Custom(COLORS[0]);
            }
            ui.selectable_value(chosen, ColorBy::Links, "links");
            if d.compared().is_some() {
                ui.selectable_value(chosen, ColorBy::Change, "what's different");
            }
            let widest = details::widest(&d.network.columns);
            for (_, column) in d.listed() {
                let is_it = matches!(chosen, ColorBy::Column(c) if *c == column.name);
                if details::line(ui, is_it, &column.name, column.values.example(), widest) {
                    *chosen = ColorBy::Column(column.name.clone());
                }
            }
        });
}

/// What decides how large nodes are.
fn size_choice(ui: &mut egui::Ui, d: &Dataset, chosen: &mut SizeBy) {
    let shown = match chosen {
        SizeBy::Same => AS_IS,
        SizeBy::Links => "links",
        SizeBy::Column(name) => name,
        SizeBy::Custom(_) => "custom value",
    };
    ui.label("Size by");
    egui::ComboBox::from_id_salt("size by")
        .selected_text(shown.to_string())
        .show_ui(ui, |ui| {
            ui.selectable_value(chosen, SizeBy::Same, AS_IS)
                .on_hover_text(AS_IS_HINT);
            ui.selectable_value(chosen, SizeBy::Links, "links");
            let is_custom = matches!(chosen, SizeBy::Custom(_));
            if ui.selectable_label(is_custom, "custom value").clicked() && !is_custom {
                *chosen = SizeBy::Custom(1.0);
            }
            let widest = details::widest(&d.network.columns);
            for (_, column) in d.listed() {
                let is_it = matches!(chosen, SizeBy::Column(c) if *c == column.name);
                if matches!(column.values, Values::Number(_))
                    && details::line(ui, is_it, &column.name, column.values.example(), widest)
                {
                    *chosen = SizeBy::Column(column.name.clone());
                }
            }
        });
}

/// Where a direction comes from that isn't up to one choice: in short, and explained.
type From = (String, String);

/// What x, y and z go by when they aren't chosen one by one, to begin with once one is. Also
/// where each comes from, if it takes the same details to work out all three.
fn together(d: &Dataset, arrangement: Arrangement) -> ([Along; 3], Option<[From; 3]>) {
    let random = [Along::Random; 3];
    match arrangement {
        Arrangement::Axes => (d.along, None),
        Arrangement::Links => ([Along::Links; 3], None),
        Arrangement::Scattered | Arrangement::Random => (random, None),
        Arrangement::Globe => (map_along(d).unwrap_or(random), from_globe(d)),
        Arrangement::Folders => {
            let hint = "Files from the same folder are together";
            (
                random,
                Some([(); 3].map(|()| ("folder".into(), hint.into()))),
            )
        }
        Arrangement::Orbits => {
            let columns = orbits::columns(&d.network).join(", ");
            let hint = format!("Worked out from {columns}, and the links to what each orbits");
            (
                random,
                Some([(); 3].map(|()| (columns.clone(), hint.clone()))),
            )
        }
    }
}

/// Which columns places on a globe come from.
fn from_globe(d: &Dataset) -> Option<[From; 3]> {
    let (latitude, longitude) = d.coordinates?;
    let name = |column: usize| &d.network.columns[column].name;
    let (lat, lon) = (name(latitude), name(longitude));
    let around = (
        format!("{lon}, {lat}"),
        format!(
            "{lon} is how far around the globe a node is, and {lat} how close to a pole, where \
             the way around is shorter"
        ),
    );
    let up = (
        lat.clone(),
        format!("{lat} is how far north a node is. North is up."),
    );
    Some([around.clone(), up, around])
}

/// Whether nodes arranged like this can be at the same spot. Other ways keep them apart.
fn can_overlap(arrangement: Arrangement) -> bool {
    match arrangement {
        Arrangement::Axes | Arrangement::Globe => true,
        Arrangement::Scattered | Arrangement::Random => true,
        Arrangement::Links | Arrangement::Folders | Arrangement::Orbits => false,
    }
}

/// Choosing what decides x, y and z, and how far each is stretched. Choosing one of them
/// puts nodes along axes, if they weren't yet.
fn axes(ui: &mut egui::Ui, d: &Dataset, looks: &mut Looks) {
    let is_along = looks.arrangement == Arrangement::Axes;
    let (mut along, from) = together(d, looks.arrangement);
    if is_along {
        along = [0, 1, 2].map(|i| d.read_along(&looks.along[i]));
    }
    let mut is_chosen = false;
    for (i, name) in DIRECTIONS.into_iter().enumerate() {
        ui.horizontal(|ui| {
            let from = from.as_ref().map(|from| &from[i]);
            is_chosen |= axis_choice(ui, d, name, (&mut along[i], from), i, &mut looks.scale);
        });
    }
    if is_along || is_chosen {
        looks.arrangement = Arrangement::Axes;
        looks.along = along.map(|a| d.write_along(a));
    }
    ui.horizontal(|ui| {
        lock(ui, &mut looks.scale);
        if can_overlap(looks.arrangement) {
            let hint = match looks.arrangement {
                Arrangement::Axes | Arrangement::Globe => {
                    "Moves nodes at exactly the same spot a little away from each other, so that \
                     each can be seen"
                }
                _ => "Keeps nodes from being right on top of each other",
            };
            ui.checkbox(&mut looks.spread, "separate overlapping nodes")
                .on_hover_text(hint);
        }
    });
}

/// Whether x, y and z have the same scale.
fn lock(ui: &mut egui::Ui, scale: &mut Scale) {
    let mut locked = scale.locked;
    let hint = "Keeps the scales of x, y and z equal. Unlocked, scrolling with Shift in the \
                3D view changes the one closest to the pointer.";
    let lock = ui.checkbox(&mut locked, "lock scales").on_hover_text(hint);
    if lock.changed() {
        scale.lock(locked);
    }
}

/// How far everything is stretched along x, y or z.
fn scale_value(ui: &mut egui::Ui, scale: &mut Scale, axis: usize) {
    let mut by = scale.along(axis);
    // As quick for small numbers as for large ones.
    let speed = by * 0.01;
    let value = egui::DragValue::new(&mut by)
        .range(scale::LEAST..=scale::MOST)
        .speed(speed)
        .max_decimals(2)
        .prefix("×");
    let hint = "Makes room between nodes, which stay as large as they are. Drag, or click and \
                type. Or hold Shift and scroll in the 3D view.";
    if ui.add(value).on_hover_text(hint).changed() {
        scale.set(axis, by);
    }
}

/// A picker for what decides one axis. If all three are decided together, it says from what.
/// Returns whether something else was chosen.
fn axis_choice(
    ui: &mut egui::Ui,
    d: &Dataset,
    name: &str,
    (choice, from): (&mut Along, Option<&From>),
    i: usize,
    scale: &mut Scale,
) -> bool {
    let now = from.is_none().then_some(*choice);
    let title = |column: usize, part: Part| {
        let name = &d.network.columns[column].name;
        match part {
            Part::Whole => name.clone(),
            _ => format!("{name}: {}", part.word()),
        }
    };
    let links = linkers::sources(d);
    let reach = d.random_reach(i);
    let decimals = if reach < 10.0 { 1 } else { 0 };
    let random = d.random_example(i).map(|at| format!("{at:.2}"));
    let random = random.unwrap_or_else(|| "random".into());
    let shown = match now {
        None => from.map(|(short, _)| short.clone()).unwrap_or_default(),
        Some(Along::Flat) => "flat".into(),
        Some(Along::Random) => random.clone(),
        Some(Along::Links) => links.clone(),
        Some(Along::Column { column, part, .. }) => title(column, part),
    };
    // Going by the column alone, since the scale has its own check tool.
    let is_chosen = |c: usize, p: Part| matches!(now, Some(Along::Column { column, part, .. }) if (column, part) == (c, p));
    let mut picked = None;
    let list = egui::ComboBox::new(("axis", i), name)
        .width(170.0)
        .truncate()
        .selected_text(shown)
        .show_ui(ui, |ui| {
            if ui
                .selectable_label(now == Some(Along::Flat), "flat")
                .clicked()
            {
                picked = Some(Along::Flat);
            }
            let widest = details::widest(&d.network.columns);
            let is_random = now == Some(Along::Random);
            if details::line(ui, is_random, "random", Some(random.clone()), widest) {
                picked = Some(Along::Random);
            }
            let by_links = now == Some(Along::Links);
            if !d.draw_links.is_empty()
                && details::line(ui, by_links, "links", Some(links.clone()), widest)
            {
                picked = Some(Along::Links);
            }
            for (column, c) in d.listed() {
                let parts = match c.values {
                    Values::Time(_) => &Part::ALL[..],
                    _ => &Part::ALL[..1],
                };
                for &part in parts {
                    let chosen = is_chosen(column, part);
                    let example = match &c.values {
                        Values::Time(times) => {
                            let first = times.iter().flatten().next();
                            first.map(|&time| part.show(time))
                        }
                        values => values.example(),
                    };
                    if details::line(ui, chosen, &title(column, part), example, widest) {
                        let log = d.suits_log(column);
                        picked = Some(Along::Column { column, part, log });
                    }
                }
            }
        });
    let by_links = format!("Linked nodes pull together. Links come from: {links}");
    let first = d.network.names.first().map_or("", String::as_str);
    let by_chance = format!(
        "The random number of the first node, {}. Each node has its own, from {:.decimals$} to \
         {reach:.decimals$}. They only spread nodes out, and mean nothing.",
        details::shorten(first),
        -reach
    );
    let hint = match now {
        None => from.map(|(_, hint)| hint.as_str()),
        Some(Along::Random) => Some(by_chance.as_str()),
        Some(Along::Links) => Some(by_links.as_str()),
        Some(_) => None,
    };
    if let Some(hint) = hint {
        list.response.on_hover_text(hint);
    }
    if let Some(picked) = picked {
        *choice = picked;
    }
    if now.is_none() || *choice != Along::Flat {
        scale_value(ui, scale, i);
    }
    if now.is_some()
        && let Along::Column { column, log, .. } = choice
        && matches!(d.network.columns[*column].values, Values::Number(_))
    {
        ui.checkbox(log, "log")
            .on_hover_text("Makes each power of ten equally long. Only shows values above 0.");
    }
    picked.is_some_and(|picked| now != Some(picked))
}

#[cfg(test)]
impl Looks {
    /// Any settings at all.
    pub fn for_tests() -> Self {
        Self {
            arrangement: Arrangement::Random,
            along: ["flat", "flat", "flat"].map(String::from),
            spread: true,
            scale: Scale::default(),
            time: None,
            percent: 100.0,
            hide_unlinked: false,
        }
    }

    /// The same along x.
    pub fn along_for_tests(x: &str) -> Self {
        let mut looks = Self::for_tests();
        looks.arrangement = Arrangement::Axes;
        looks.along[0] = x.into();
        looks
    }
}
