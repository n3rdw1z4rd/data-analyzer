//! How everything is arranged and looks, as settings that boxes in the node graph
//! show and change. The app keeps the settings; the boxes are where they're edited.
//! That way a tool can change them too, and the boxes always say what's going on.

use std::collections::HashMap;

use da_analysis::axes::Part;
use da_analysis::filter::Analysis;
use da_core::Values;
use da_core::repository::Wires;
use eframe::egui;

use super::App;
use super::analyses::{Choices, Listed, Summary};
use super::boxes::Pick;
use super::details;
use super::files::FolderBox;
use super::legend::Entry;
use super::rule::with_commas;
use super::searching::Searching;
use crate::dataset::{Along, Arrangement, Dataset, Source};
use crate::timeline::Timeline;

/// What decides the nodes' colours.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum ColourBy {
    Nothing,
    /// What's different from the version it's compared with.
    Change,
    Column(String),
}

/// Every setting that a box shows. Columns go by name, because their numbers change
/// when results are added or taken out.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Looks {
    arrangement: Arrangement,
    /// What decides x, y and z, as project files say it.
    along: [String; 3],
    spread: bool,
    pub time: Option<String>,
    colour: ColourBy,
    /// A column, or the number of links.
    size: Option<String>,
    percent: f32,
    hide_unlinked: bool,
    wires: Option<Wires>,
}

/// Something a box asked for that isn't a setting.
#[derive(Clone, Debug)]
pub(super) enum Wish {
    /// Layers, which have to be found first.
    FindLayers,
    /// Use a tool.
    Run(Analysis),
    /// Stop the tool that's at work.
    Stop,
    /// Show everything a box found, beside the graph.
    List(Listed),
    /// Load earlier versions of the file.
    LoadHistory,
    /// Open something, or read it another way.
    Load(Source),
    /// Take out the links that a rule made.
    RemoveRuleLinks,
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

/// The boxes' controls, and what was changed with them.
pub(super) struct Controls<'a> {
    pub dataset: &'a Dataset,
    pub looks: Looks,
    pub wish: Option<Wish>,
    /// The folders to choose from, if there are any.
    pub folders: Option<FolderBox>,
    /// How far to scroll them.
    pub scrolled: egui::Vec2,
    /// Where they were drawn, among the boxes.
    pub folder_list: Option<egui::Rect>,
    /// What the colours mean, and whether to show all of them.
    pub legend: Vec<Entry>,
    pub legend_open: bool,
    /// The moment being looked at.
    pub timeline: Option<Timeline>,
    /// The tools' settings, and what they have to say.
    pub choices: Choices,
    pub summaries: HashMap<Analysis, Summary>,
    /// What was found inside files.
    pub searching: &'a Searching,
    /// Begin typing in the first box for that.
    pub focus_search: bool,
    /// Whether a tool can start.
    pub can_run: bool,
    /// Nothing can change while a file is read or written.
    pub busy: bool,
}

/// Ways to arrange nodes, as the box lists them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Place {
    Links,
    Folders,
    Globe,
    Map,
    Layers,
    Orbits,
    Axes,
}

impl Place {
    const ALL: [Place; 7] = [
        Place::Links,
        Place::Folders,
        Place::Globe,
        Place::Map,
        Place::Layers,
        Place::Orbits,
        Place::Axes,
    ];

    fn title(self) -> &'static str {
        match self {
            Self::Links => "by links",
            Self::Folders => "by folder",
            Self::Globe => "on a globe",
            Self::Map => "on a flat map",
            Self::Layers => "in layers",
            Self::Orbits => "by orbit",
            Self::Axes => "along axes",
        }
    }

    /// Whether a network can be arranged like this, or why not.
    fn suits(self, d: &Dataset) -> Result<(), &'static str> {
        let (can, or) = match self {
            Self::Links => (!d.draw_links.is_empty(), "There are no links"),
            Self::Layers => (d.file_links() > 0, "Needs links with a direction"),
            Self::Folders => (d.files.is_some(), "Only for a repository or folder"),
            Self::Globe | Self::Map => (d.coordinates.is_some(), "Needs latitude and longitude"),
            Self::Orbits => (d.has_orbits(), "Only for planets, moons and the like"),
            Self::Axes => (true, ""),
        };
        // Rust: `then_some(()).ok_or(..)` turns a yes or no into a `Result`.
        can.then_some(()).ok_or(or)
    }
}

/// What puts places on Earth on a flat map, if they're known.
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
        let map = map_along(d).map(write);
        let is_along = |all: &Option<[String; 3]>| Some(&self.looks.along) == all.as_ref();
        let now = match self.looks.arrangement {
            Arrangement::Links => Some(Place::Links),
            Arrangement::Folders => Some(Place::Folders),
            Arrangement::Globe => Some(Place::Globe),
            Arrangement::Orbits => Some(Place::Orbits),
            Arrangement::Axes if is_along(&layers) => Some(Place::Layers),
            Arrangement::Axes if is_along(&map) => Some(Place::Map),
            Arrangement::Axes => Some(Place::Axes),
            Arrangement::Scattered => None,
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
            Some(Place::Links) => looks.arrangement = Arrangement::Links,
            Some(Place::Folders) => looks.arrangement = Arrangement::Folders,
            Some(Place::Globe) => looks.arrangement = Arrangement::Globe,
            Some(Place::Orbits) => looks.arrangement = Arrangement::Orbits,
            Some(Place::Layers) => match layers {
                Some(along) => (looks.arrangement, looks.along) = (Arrangement::Axes, along),
                None => self.wish = Some(Wish::FindLayers),
            },
            Some(Place::Map) => {
                if let Some(along) = map {
                    (looks.arrangement, looks.along) = (Arrangement::Axes, along);
                }
            }
            Some(Place::Axes) => {
                // Something to begin with, if no column was ever chosen.
                let along = [0, 1, 2].map(|i| d.read_along(&looks.along[i]));
                if !along.iter().any(|a| matches!(a, Along::Column { .. })) {
                    looks.along = write(first_along(d));
                }
                looks.arrangement = Arrangement::Axes;
            }
        }
        if looks.arrangement == Arrangement::Axes {
            ui.add_enabled_ui(!self.busy, |ui| axes(ui, d, looks));
        }
    }

    /// Choosing colours, sizes and which links to draw.
    pub fn look(&mut self, ui: &mut egui::Ui) {
        let d = self.dataset;
        ui.horizontal(|ui| colour_choice(ui, d, &mut self.looks.colour));
        self.legend(ui);
        ui.horizontal(|ui| size_choice(ui, d, &mut self.looks.size));
        if let Some(wires) = &mut self.looks.wires {
            ui.add_enabled_ui(!self.busy, |ui| {
                ui.horizontal(|ui| wires_choice(ui, d, wires));
            });
        }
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

impl App {
    /// The settings as they are now.
    pub(super) fn looks(&self) -> Option<Looks> {
        let d = self.dataset.as_ref()?;
        let name = |column: usize| d.network.columns[column].name.clone();
        Some(Looks {
            arrangement: d.arrangement,
            along: d.along.map(|along| d.write_along(along)),
            spread: d.spread,
            time: self.timeline.as_ref().map(|t| name(t.column)),
            colour: match (self.colouring.by_change, self.colouring.column) {
                (true, _) => ColourBy::Change,
                (_, Some(column)) => ColourBy::Column(name(column)),
                _ => ColourBy::Nothing,
            },
            size: d.size_by.map(name),
            percent: self.links_percent,
            hide_unlinked: d.hides_unlinked(),
            wires: d.files.as_ref().map(|f| f.wires),
        })
    }

    /// Make the settings like this, doing only what's needed for that. Anything that
    /// isn't there any more is left alone.
    pub(super) fn apply_looks(&mut self, ctx: &egui::Context, new: &Looks, undoing: bool) {
        let Some(now) = self.looks() else { return };
        self.links_percent = new.percent;
        if let Some(wires) = new.wires.filter(|_| new.wires != now.wires) {
            self.set_wires(wires);
        }
        if new.hide_unlinked != now.hide_unlinked {
            self.hide_unlinked(ctx, new.hide_unlinked);
        }
        let Some(d) = &mut self.dataset else { return };
        d.spread = new.spread;
        let axes = |l: &Looks| (l.along.clone(), l.spread);
        let is_moved = new.arrangement != now.arrangement
            || (new.arrangement == Arrangement::Axes && axes(new) != axes(&now));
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
                Arrangement::Axes => self.arrange_on_axes(ctx, along),
            }
        }
        if new.size != now.size {
            let column = new.size.as_ref().map(|name| self.column_named(name));
            // A column that's gone is no reason to size by links instead.
            if let (Some(d), None | Some(Some(_))) = (&mut self.dataset, column) {
                d.size_by = column.flatten();
                d.resize();
                self.recolour();
            }
        }
        if new.colour != now.colour {
            self.colour_by(&new.colour);
        }
        if new.time != now.time {
            match &new.time {
                None => self.set_time(None),
                Some(name) => {
                    if let Some(column) = self.column_named(name) {
                        self.set_time(Some(column));
                    }
                }
            }
        }
    }

    fn column_named(&self, name: &str) -> Option<usize> {
        let columns = &self.dataset.as_ref()?.network.columns;
        columns.iter().position(|c| c.name == name)
    }

    /// Colour nodes by something else.
    fn colour_by(&mut self, by: &ColourBy) {
        let Some(d) = &self.dataset else { return };
        let colouring = match by {
            ColourBy::Nothing => d.colouring(None),
            ColourBy::Change if d.compared().is_some() => d.colouring_by_change(),
            ColourBy::Change => return,
            ColourBy::Column(name) => match self.column_named(name) {
                Some(column) => d.colouring(Some(column)),
                None => return,
            },
        };
        self.colouring = colouring;
        self.recolour();
    }

    /// Do what a box asked for.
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
            Wish::LoadHistory => self.load_history(ctx),
            Wish::Load(source) => self.load(ctx, source),
            Wish::RemoveRuleLinks => {
                if !self.rule.is_busy() {
                    self.start_rule(ctx, true);
                }
            }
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
            Wish::Pick(pick) => self.boxes.pick(&pick),
        }
    }
}

/// Which detail decides the nodes' colours.
fn colour_choice(ui: &mut egui::Ui, d: &Dataset, chosen: &mut ColourBy) {
    let shown = match chosen {
        ColourBy::Change => "what's different",
        ColourBy::Column(name) => name,
        ColourBy::Nothing => "nothing",
    };
    ui.label("Colour by");
    egui::ComboBox::from_id_salt("colour by")
        .selected_text(shown.to_string())
        .show_ui(ui, |ui| {
            if d.compared().is_some() {
                ui.selectable_value(chosen, ColourBy::Change, "what's different");
            }
            ui.selectable_value(chosen, ColourBy::Nothing, "nothing");
            let widest = details::widest(&d.network.columns);
            for column in &d.network.columns {
                let is_it = matches!(chosen, ColourBy::Column(c) if *c == column.name);
                if matches!(column.values, Values::Text(_))
                    && details::line(ui, is_it, &column.name, column.values.example(), widest)
                {
                    *chosen = ColourBy::Column(column.name.clone());
                }
            }
        });
}

/// What decides how large nodes are.
fn size_choice(ui: &mut egui::Ui, d: &Dataset, chosen: &mut Option<String>) {
    ui.label("Size by");
    egui::ComboBox::from_id_salt("size by")
        .selected_text(chosen.clone().unwrap_or("links".into()))
        .show_ui(ui, |ui| {
            ui.selectable_value(chosen, None, "links");
            let widest = details::widest(&d.network.columns);
            for column in &d.network.columns {
                let is_it = chosen.as_ref() == Some(&column.name);
                if matches!(column.values, Values::Number(_))
                    && details::line(ui, is_it, &column.name, column.values.example(), widest)
                {
                    *chosen = Some(column.name.clone());
                }
            }
        });
}

/// What links between files stand for.
fn wires_choice(ui: &mut egui::Ui, d: &Dataset, chosen: &mut Wires) {
    let has_commits = (d.files.as_ref()).is_some_and(|f| !f.repository.commits.is_empty());
    let word = |wires| match wires {
        Wires::Imports => "imports",
        Wires::Together => "changes together",
    };
    ui.label("Links are");
    egui::ComboBox::from_id_salt("links are")
        .selected_text(word(*chosen))
        .width(150.0)
        .show_ui(ui, |ui| {
            ui.selectable_value(chosen, Wires::Imports, word(Wires::Imports))
                .on_hover_text("From each file to the files it imports, includes or uses");
            ui.add_enabled_ui(has_commits, |ui| {
                ui.selectable_value(chosen, Wires::Together, word(Wires::Together))
                    .on_hover_text(
                        "Between files that the same commits keep changing. That can be \
                         chance: it doesn't show that one affects the other.",
                    );
            });
        });
}

/// Choosing what decides x, y and z.
fn axes(ui: &mut egui::Ui, d: &Dataset, looks: &mut Looks) {
    for (i, name) in ["x", "y", "z"].iter().enumerate() {
        let mut along = d.read_along(&looks.along[i]);
        ui.horizontal(|ui| axis_choice(ui, d, name, &mut along, i));
        looks.along[i] = d.write_along(along);
    }
    ui.checkbox(&mut looks.spread, "pull apart")
        .on_hover_text("Moves nodes at the same spot a little away from each other");
}

/// A picker for what decides one axis.
fn axis_choice(ui: &mut egui::Ui, d: &Dataset, name: &str, choice: &mut Along, i: usize) {
    let title = |column: usize, part: Part| {
        let name = &d.network.columns[column].name;
        match part {
            Part::Whole => name.clone(),
            _ => format!("{name}: {}", part.word()),
        }
    };
    let shown = match *choice {
        Along::Flat => "flat".into(),
        Along::Links => "from links".into(),
        Along::Column { column, part, .. } => title(column, part),
    };
    // Going by the column alone, since the scale has its own tick box.
    let is_chosen = |c: usize, p: Part| matches!(*choice, Along::Column { column, part, .. } if (column, part) == (c, p));
    let mut picked = None;
    egui::ComboBox::new(("axis", i), name)
        .width(170.0)
        .truncate()
        .selected_text(shown)
        .show_ui(ui, |ui| {
            if ui
                .selectable_label(*choice == Along::Flat, "flat")
                .clicked()
            {
                picked = Some(Along::Flat);
            }
            if !d.draw_links.is_empty()
                && ui
                    .selectable_label(*choice == Along::Links, "from links")
                    .clicked()
            {
                picked = Some(Along::Links);
            }
            let widest = details::widest(&d.network.columns);
            for (column, c) in d.network.columns.iter().enumerate() {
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
    if let Some(picked) = picked {
        *choice = picked;
    }
    if let Along::Column { column, log, .. } = choice
        && matches!(d.network.columns[*column].values, Values::Number(_))
    {
        ui.checkbox(log, "log")
            .on_hover_text("Makes each power of ten equally long. Only shows values above 0.");
    }
}
