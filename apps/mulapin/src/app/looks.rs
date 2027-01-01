//! How everything is arranged and looks. Colors and sizes are kept in their tools, which are
//! about the nodes that come in. The rest are settings that tools in the node graph
//! show and change. The app keeps the settings; the tools are where they're edited.
//! That way an analysis can change them too, and the tools always say what's going on.

use std::collections::{BTreeMap, HashMap, HashSet};

use da_analysis::axes::Part;
use da_analysis::filter::{Analysis, Appearance, ColorBy, SizeBy};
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
use super::work::Tab;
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
    /// The columns with longitude and latitude that someone chose for a globe.
    globe: Option<[String; 2]>,
    pub spread: bool,
    pub scale: Scale,
    pub time: Option<String>,
    percent: f32,
    hide_unlinked: bool,
}

/// What x, y and z are called where settings are written down.
const AXES: [&str; 3] = ["axis x", "axis y", "axis z"];

/// The same for the columns that a globe goes by.
const GLOBE: [&str; 2] = ["globe longitude", "globe latitude"];

/// The longitude and latitude that were chosen for a globe, if any were.
pub(crate) fn globe_in(settings: &BTreeMap<String, String>) -> Option<[String; 2]> {
    let [lon, lat] = GLOBE.map(|name| settings.get(name).cloned());
    Some([lon?, lat?])
}

/// Write those down.
pub(super) fn save_globe(globe: Option<&[String; 2]>, put: &mut impl FnMut(&str, String)) {
    for (name, column) in GLOBE.iter().zip(globe.into_iter().flatten()) {
        put(name, column.clone());
    }
}

impl Looks {
    /// Write them down by the names that projects use.
    pub fn save(&self, put: &mut impl FnMut(&str, String)) {
        put("arrangement", self.arrangement.word().into());
        for (name, along) in AXES.iter().zip(&self.along) {
            put(name, along.clone());
        }
        save_globe(self.globe.as_ref(), put);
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
            globe: globe_in(settings),
            spread: is_on("spread", now.spread),
            scale: Scale::read(settings).unwrap_or(now.scale),
            time: get("time").cloned(),
            percent: percent.map_or(now.percent, |v| v.clamp(0.0, 100.0)),
            hide_unlinked: is_on("hide unlinked", now.hide_unlinked),
        }
    }

    /// The columns that decide places and time.
    pub fn columns(&self) -> Vec<String> {
        let is_globe = self.arrangement == Arrangement::Globe;
        let globe = self.globe.iter().flatten().filter(|_| is_globe).cloned();
        let is_used = self.arrangement == Arrangement::Axes;
        let axes = self.along.iter().filter(|_| is_used);
        // As `Dataset::write_along` puts it.
        let axes = axes.filter_map(|text| text.strip_prefix("column|")?.splitn(3, '|').nth(2));
        let places = axes.map(String::from).chain(globe);
        places.chain(self.time.clone()).collect()
    }

    /// The columns that decide places.
    pub fn place_columns(&self) -> Vec<String> {
        self.clone().without_time().columns()
    }

    /// The same, saying which columns a globe goes by even if nobody chose them.
    pub fn with_globe_of(self, d: &Dataset) -> Self {
        let globe = match self.arrangement {
            Arrangement::Globe => d.globe_names(),
            _ => self.globe,
        };
        Self { globe, ..self }
    }

    /// The same without what a Timeline tool decides.
    pub fn without_time(self) -> Self {
        Self { time: None, ..self }
    }

    /// Whether nodes are in the same places.
    pub fn has_same_places(&self, other: &Self) -> bool {
        (self.arrangement, &self.along, &self.globe)
            == (other.arrangement, &other.along, &other.globe)
    }

    /// The same with nodes in the places of `other`.
    pub fn with_places_of(&self, other: &Self) -> Self {
        Self {
            arrangement: other.arrangement,
            along: other.along.clone(),
            globe: other.globe.clone(),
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
        let is_chosen = self.arrangement == Arrangement::Globe
            && self
                .globe
                .as_ref()
                .is_some_and(|g| d.numbers_named(g).is_some());
        if is_nowhere || !is_chosen && place.is_some_and(|p| p.suits(d).is_err()) {
            self.arrangement = d.arrangement;
            self.along = d.along.map(|a| d.write_along(a));
        }
        self
    }
}

/// Something a tool asked for that isn't a setting.
#[derive(Clone, Debug)]
pub(super) enum Wish {
    /// Use an analysis.
    Run(Analysis),
    /// Stop the analysis that's at work.
    Stop,
    /// Show everything a tool found, beside the graph.
    List(Listed),
    /// Go to the tab with the pins.
    ShowPins,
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
    Orbits,
    Axes,
    Random,
}

impl Place {
    const ALL: [Place; 6] = [
        Place::Axes,
        Place::Random,
        Place::Folders,
        Place::Links,
        Place::Orbits,
        Place::Globe,
    ];

    fn title(self) -> &'static str {
        match self {
            Self::Links => "by links",
            Self::Folders => "by folder",
            Self::Globe => "on a globe",
            Self::Orbits => "by orbit",
            Self::Axes => "along axes",
            Self::Random => "at random",
        }
    }

    /// Whether a network can be arranged like this, or why not.
    fn suits(self, d: &Dataset) -> Result<(), &'static str> {
        let (can, or) = match self {
            Self::Links => (!d.draw_links.is_empty(), "There are no links"),
            Self::Folders => (d.files.is_some(), "Only for a repository or folder"),
            Self::Orbits => (d.has_orbits(), "Only for planets, moons and the like"),
            // Which columns they go by is up to whoever chooses them.
            Self::Axes | Self::Globe | Self::Random => (true, ""),
        };
        // Rust: `then_some(()).ok_or(..)` turns a yes or no into a `Result`.
        can.then_some(()).ok_or(or)
    }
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
        let now = match self.looks.arrangement {
            Arrangement::Links => Some(Place::Links),
            Arrangement::Folders => Some(Place::Folders),
            Arrangement::Globe => Some(Place::Globe),
            Arrangement::Orbits => Some(Place::Orbits),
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
            Some(Place::Globe) => {
                // Something to begin with, if it's not known which columns are right.
                if d.globe_columns().is_none() {
                    looks.globe = d.globe_guess();
                }
                looks.arrangement = Arrangement::Globe;
            }
            Some(Place::Orbits) => looks.arrangement = Arrangement::Orbits,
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
        if chosen.is_some() && !has_lock(looks.arrangement) {
            looks.scale.lock(true);
        }
        match looks.arrangement {
            Arrangement::Axes => {
                ui.add_enabled_ui(!self.busy, |ui| axes(ui, d, looks));
            }
            Arrangement::Globe => {
                ui.add_enabled_ui(!self.busy, |ui| globe(ui, d, looks));
            }
            _ => scales(ui, looks),
        }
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
            globe: d.globe.clone(),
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
        let was_globe = d.globe_columns();
        if (new.globe.as_ref()).is_none_or(|g| d.numbers_named(g).is_some()) {
            d.globe.clone_from(&new.globe);
            // The app finds the usual ones by itself, also in other data.
            if d.globe_columns() == d.coordinates {
                d.globe = None;
            }
        }
        let is_moved = new.arrangement != now.arrangement
            || (new.arrangement == Arrangement::Axes && new.along != now.along)
            || (new.arrangement == Arrangement::Globe && d.globe_columns() != was_globe)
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
            Wish::Run(analysis) => self.ask_for(analysis),
            Wish::Stop => self.stop_analysis(),
            Wish::List(listed) => {
                let is_open = self.analyses.listed == Some(listed);
                self.analyses.listed = (!is_open).then_some(listed);
            }
            Wish::ShowPins => self.show_tab(Tab::Pins),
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
            let is_custom = matches!(chosen, ColorBy::Custom(_));
            if ui.selectable_label(is_custom, "custom color").clicked() && !is_custom {
                *chosen = ColorBy::Custom(COLORS[0]);
            }
            ui.selectable_value(chosen, ColorBy::Links, "links");
            ui.selectable_value(chosen, ColorBy::Nothing, "nothing");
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
            let is_custom = matches!(chosen, SizeBy::Custom(_));
            if ui.selectable_label(is_custom, "custom value").clicked() && !is_custom {
                *chosen = SizeBy::Custom(1.0);
            }
            ui.selectable_value(chosen, SizeBy::Links, "links");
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

/// Whether nodes arranged like this can be at the same spot. Other ways keep them apart.
fn can_overlap(arrangement: Arrangement) -> bool {
    match arrangement {
        Arrangement::Axes | Arrangement::Globe => true,
        Arrangement::Scattered | Arrangement::Random => true,
        Arrangement::Links | Arrangement::Folders | Arrangement::Orbits => false,
    }
}

/// How far everything is stretched, when x, y and z don't come from details one by one.
fn scales(ui: &mut egui::Ui, looks: &mut Looks) {
    ui.horizontal(|ui| {
        ui.label("Scale");
        // Each direction has its own once they aren't locked. Older projects can have that
        // for any layout.
        let shown = if looks.scale.locked { 1 } else { 3 };
        for (axis, name) in DIRECTIONS.into_iter().enumerate().take(shown) {
            if shown > 1 {
                ui.weak(name);
            }
            scale_value(ui, &mut looks.scale, axis);
        }
    });
    checks(ui, looks);
}

/// Choosing what decides x, y and z, and how far each is stretched.
fn axes(ui: &mut egui::Ui, d: &Dataset, looks: &mut Looks) {
    for (i, name) in DIRECTIONS.into_iter().enumerate() {
        let mut along = d.read_along(&looks.along[i]);
        ui.horizontal(|ui| axis_choice(ui, d, name, &mut along, i, &mut looks.scale));
        looks.along[i] = d.write_along(along);
    }
    checks(ui, looks);
}

/// Choosing which columns say where nodes are on a globe.
fn globe(ui: &mut egui::Ui, d: &Dataset, looks: &mut Looks) {
    let mut chosen = d.globe_names().unwrap_or_default();
    let rows = [
        (
            "longitude",
            "How far around the globe, in degrees: from -180 to 180, or from 0 to 360",
        ),
        (
            "latitude",
            "How far north, in degrees: from -90 at the South Pole to 90 at the North Pole",
        ),
    ];
    let widest = details::widest(&d.network.columns);
    let mut is_changed = false;
    for ((title, hint), now) in rows.into_iter().zip(&mut chosen) {
        ui.horizontal(|ui| {
            // Both are equally wide, so that the lists line up.
            ui.label(format!("{title:<9}")).on_hover_text(hint);
            let list = egui::ComboBox::from_id_salt(title)
                .width(170.0)
                .truncate()
                .selected_text(match now.is_empty() {
                    true => "choose a column",
                    false => now.as_str(),
                })
                .show_ui(ui, |ui| {
                    for (_, c) in d.listed() {
                        let is_it = c.name == *now;
                        if matches!(c.values, Values::Number(_))
                            && details::line(ui, is_it, &c.name, c.values.example(), widest)
                        {
                            now.clone_from(&c.name);
                            is_changed = true;
                        }
                    }
                });
            list.response.on_hover_text(hint);
        });
    }
    if is_changed {
        // The first choice does for both, until the other is made.
        let [lon, lat] = chosen;
        looks.globe = Some(match (lon.is_empty(), lat.is_empty()) {
            (true, _) => [lat.clone(), lat],
            (_, true) => [lon.clone(), lon],
            _ => [lon, lat],
        });
    }
    scales(ui, looks);
}

/// The settings below the scales.
fn checks(ui: &mut egui::Ui, looks: &mut Looks) {
    if has_lock(looks.arrangement) {
        lock(ui, &mut looks.scale);
    }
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
}

/// Whether x, y and z can have scales of their own. For nodes arranged in other ways, one
/// direction means no more than another.
fn has_lock(arrangement: Arrangement) -> bool {
    matches!(arrangement, Arrangement::Axes | Arrangement::Globe)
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

/// A picker for what decides one axis.
fn axis_choice(
    ui: &mut egui::Ui,
    d: &Dataset,
    name: &str,
    choice: &mut Along,
    i: usize,
    scale: &mut Scale,
) {
    let now = *choice;
    let title = |column: usize, part: Part| {
        let name = &d.network.columns[column].name;
        match part {
            Part::Whole => name.clone(),
            _ => format!("{name}: {}", part.word()),
        }
    };
    let sources = linkers::sources(d);
    let links = match sources.as_slice() {
        [one] => one.clone(),
        several => format!("from {} tools", several.len()),
    };
    let reach = d.random_reach(i);
    let decimals = if reach < 10.0 { 1 } else { 0 };
    let shown = match now {
        Along::Flat => "flat".into(),
        Along::Random => "random".into(),
        Along::Links => "links".into(),
        Along::Column { column, part, .. } => title(column, part),
    };
    // Going by the column alone, since the scale has its own check tool.
    let is_chosen = |c: usize, p: Part| matches!(now, Along::Column { column, part, .. } if (column, part) == (c, p));
    let mut picked = None;
    let list = egui::ComboBox::new(("axis", i), name)
        .width(170.0)
        .truncate()
        .selected_text(shown)
        .show_ui(ui, |ui| {
            if ui.selectable_label(now == Along::Flat, "flat").clicked() {
                picked = Some(Along::Flat);
            }
            let widest = details::widest(&d.network.columns);
            let by_links = now == Along::Links;
            if !d.draw_links.is_empty()
                && details::line(ui, by_links, "links", Some(links.clone()), widest)
            {
                picked = Some(Along::Links);
            }
            let is_random = now == Along::Random;
            if details::line(ui, is_random, "random", None, widest) {
                picked = Some(Along::Random);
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
    let by_links = format!(
        "Linked nodes pull together, and where they end up is their place. Links come from:\n{}",
        sources.join("\n")
    );
    let by_chance = format!(
        "Each node gets a number of its own, from {:.decimals$} to {reach:.decimals$}. They only \
         spread nodes out, and mean nothing.",
        -reach
    );
    let hint = match now {
        Along::Random => Some(by_chance.as_str()),
        Along::Links => Some(by_links.as_str()),
        Along::Flat | Along::Column { .. } => None,
    };
    if let Some(hint) = hint {
        list.response.on_hover_text(hint);
    }
    if let Some(picked) = picked {
        *choice = picked;
    }
    if *choice != Along::Flat {
        scale_value(ui, scale, i);
    }
    if let Along::Column { column, log, .. } = choice
        && matches!(d.network.columns[*column].values, Values::Number(_))
    {
        ui.checkbox(log, "log")
            .on_hover_text("Makes each power of ten equally long. Only shows values above 0.");
    }
}

#[cfg(test)]
impl Looks {
    /// Any settings at all.
    pub fn for_tests() -> Self {
        Self {
            arrangement: Arrangement::Random,
            along: ["flat", "flat", "flat"].map(String::from),
            globe: None,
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
