//! Filters made of tools joined by wires. Each tool takes a set of nodes and passes on
//! another; tools at the end say what happens to the nodes that got there.

use std::collections::{BTreeMap, HashMap, HashSet};

use da_core::time::{DateOrder, parse, start_of_month, year_and_month};
use da_core::{Network, Values};
use serde::{Deserialize, Deserializer, Serialize};

use crate::extract::Convert;
use crate::gradient::Gradient;
use crate::layers::{Dependencies, Toward};
use crate::linking::{Linker, Making};

/// More tools than this aren't read from a file.
const MOST_TOOLES: usize = 500;
/// Nor are more wires.
const MOST_WIRES: usize = 5_000;
/// How much room the usual tools for settings take in a row.
const SETTINGS_ROOM: f32 = 610.0;
/// How much a tool that makes links takes.
const LINKER_ROOM: f32 = 385.0;

/// Tools and the wires between them. Where several wires lead into one input, it gets
/// the nodes from any of them.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Filter {
    /// The tools, in no particular order.
    /// Project files call them boxes, as the app once did.
    #[serde(rename = "boxes")]
    pub tools: Vec<Placed>,
    /// The wires, from one tool into another.
    pub wires: Vec<Wire>,
}

/// A tool, and where it's drawn.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Placed {
    /// The place of its corner.
    pub at: [f32; 2],
    /// The color of the nodes it passes on, if it gives them one: red, green and blue.
    /// Filters have it with their other settings.
    // Rust: `alias` also reads projects from before the app used American spelling.
    #[serde(default, alias = "colour", skip_serializing_if = "Option::is_none")]
    pub color: Option<[u8; 3]>,
    /// It's drawn without its widest part.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub narrow: bool,
    /// It's switched off, so nodes go through it as if it weren't there.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub off: bool,
    /// What it does.
    pub step: Step,
}

impl Placed {
    /// A tool that leaves colors alone.
    pub fn new(at: [f32; 2], step: Step) -> Self {
        Self {
            at,
            color: None,
            narrow: false,
            off: false,
            step,
        }
    }
}

/// A wire. Tools are numbered by their place in [`Filter::tools`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Wire {
    /// The tool it comes from.
    pub from: usize,
    /// The tool it leads to.
    pub to: usize,
    /// Which of that tool's inputs, from 0.
    pub input: usize,
}

/// What a tool does.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Step {
    /// What's open. All nodes come out.
    Data,
    /// Keep only files in this folder, or in folders inside it. Empty lets everything
    /// through.
    Folder(String),
    /// Keep only nodes with a certain detail.
    Where(Where),
    /// Keep only files with some text in them.
    Search(Search),
    /// Keep only these nodes.
    These(These),
    /// Keep only what's selected and what's linked to it. Without a selection,
    /// everything passes.
    Near(Grow),
    /// Add nodes that are linked.
    Grow(Grow),
    /// Make one set of two.
    Combine(Combine),
    /// Everything that didn't come in.
    Invert,
    /// Where the app shows how nodes are arranged, and what decides x, y and z. Nodes just
    /// pass through.
    // Rust: projects saved before it got this name still say "Arrange".
    #[serde(rename = "Arrange")]
    Layout,
    /// Where the app shows what to play through, such as time. Nodes just pass through.
    #[serde(rename = "Axes")]
    Timeline,
    /// Decide how the nodes look that come in. They all pass through.
    Appearance(Appearance),
    /// Where the app looks for something among the nodes, and says what it found. They
    /// just pass through, with what was found as new details.
    Analyze(Analysis),
    /// Where the app reads something else out of columns, such as x and y from text. Nodes
    /// just pass through, with that as new details.
    Table(#[serde(deserialize_with = "read_conversions")] Vec<Conversion>),
    /// Make links between the nodes that come in, which all pass through.
    Link(Linker),
    /// Go by what a version control system, such as Git, knows about the files. While this
    /// is in use, the app reads their history: only what's kept there, with who changed it
    /// and when.
    History(String),
    /// The end: do something with the nodes.
    Show(Show),
}

/// A column to turn into something else.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Conversion {
    /// The column's name. Empty until one is chosen.
    pub column: String,
    /// What to turn it into, if that's chosen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<Convert>,
}

/// Reads what a table tool converts. There's always something to choose in it, so an empty
/// one gets a line.
fn read_conversions<'de, D: Deserializer<'de>>(from: D) -> Result<Vec<Conversion>, D::Error> {
    // Rust: "untagged" tries one after the other, until the data fits.
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Saved {
        List(Vec<Conversion>),
        /// How projects had it when the tool listed every column.
        ByName(BTreeMap<String, Convert>),
    }
    let mut all = match Saved::deserialize(from)? {
        Saved::List(all) => all,
        Saved::ByName(all) => all
            .into_iter()
            .map(|(column, to)| Conversion {
                column,
                to: Some(to),
            })
            .collect(),
    };
    if all.is_empty() {
        all.push(Conversion::default());
    }
    Ok(all)
}

/// What to look for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Analysis {
    /// Groups with many links between them.
    Communities,
    /// Nodes that much runs through or hangs on.
    KeyNodes,
    /// Links and nodes that don't fit.
    Odd,
    /// Layers and circles of what needs what.
    Dependencies,
}

impl Analysis {
    /// All of them, in the order they're listed.
    pub const ALL: [Self; 4] = [
        Self::Communities,
        Self::KeyNodes,
        Self::Odd,
        Self::Dependencies,
    ];
}

/// How nodes look.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Appearance {
    /// What decides their colors.
    pub color: ColorBy,
    /// What decides their sizes.
    pub size: SizeBy,
    /// Colors that were chosen for words: by the name of their column, then by the word.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub chosen: BTreeMap<String, BTreeMap<String, [u8; 3]>>,
    /// The colors of numbers and dates.
    #[serde(skip_serializing_if = "Gradient::is_usual")]
    pub gradient: Gradient,
}

impl Appearance {
    /// Whether it leaves everything as it is.
    pub fn is_same(&self) -> bool {
        *self == Self::default()
    }

    /// For the first tool of its kind, with none before it to go by.
    pub fn first() -> Self {
        Self {
            color: ColorBy::Nothing,
            size: SizeBy::Links,
            ..Self::default()
        }
    }
}

/// What decides the colors of nodes.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ColorBy {
    /// They stay as a tool before it made them.
    #[default]
    Same,
    /// All are gray.
    Nothing,
    /// What's different from the version it's compared with.
    Change,
    /// How many links they have.
    Links,
    /// A column, by its name.
    Column(String),
    /// All get this one: red, green and blue.
    Custom([u8; 3]),
}

/// What decides the sizes of nodes.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum SizeBy {
    /// They stay as a tool before it made them.
    #[default]
    Same,
    /// How many links they have.
    Links,
    /// A column, by its name.
    Column(String),
    /// All are this large. 1 is the size of nodes in a network without links.
    Custom(f32),
}

/// A test that nodes have to pass.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Where {
    /// What's tested.
    pub field: Field,
    /// How.
    pub test: Test,
    /// What it's compared with, as it was typed. Empty lets everything through.
    pub value: String,
    /// Keep the nodes that fail instead.
    pub not: bool,
    /// More tests in the same tool. Those that these have in turn don't count.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub more: Vec<Where>,
    /// With more tests: passing one of them is enough.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub any: bool,
}

/// Something known about each node.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Field {
    /// Its name.
    Name,
    /// How many links it has.
    Links,
    /// Whether it's selected. There's nothing to compare that with.
    Selected,
    /// Whether it has a pin. The same goes for that.
    Pinned,
    /// A column, by its name.
    Column(String),
}

/// How to compare. Capitals don't matter, except that `Is` and `Within` go by them if
/// anything has exactly what was typed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Test {
    /// It's the same. For dates, it's in that year, month or day.
    Is,
    /// It has this in it somewhere.
    Contains,
    /// It begins with this.
    StartsWith,
    /// It's this folder, or one inside it.
    Within,
    /// It's this much or more, or then or later.
    AtLeast,
    /// It's this much or less, or then or earlier.
    AtMost,
    /// It has any value at all.
    Known,
}

/// Text to look for inside files.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(default)]
pub struct Search {
    /// The text, as it was typed. Empty lets everything through.
    pub text: String,
    /// Capitals matter.
    pub case: bool,
    /// Only whole words.
    pub words: bool,
    /// The text is a regular expression.
    pub pattern: bool,
    /// Keep the files without it instead.
    pub not: bool,
}

/// A list of nodes.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct These {
    /// What they are together.
    pub what: String,
    /// Their names, which stay the same from version to version.
    pub names: Vec<String>,
}

/// How to add linked nodes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Grow {
    /// Which links to follow.
    pub along: Follow,
    /// How many links far. 0 is as far as they go.
    pub steps: u32,
    /// Pass on the nodes it began with too.
    pub keep: bool,
}

/// Which links to follow.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Follow {
    /// To what's needed.
    Needs,
    /// To what needs it.
    NeededBy,
    /// Any link, either way.
    Links,
}

/// How to make one set of two.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Combine {
    /// Nodes in both.
    Both,
    /// Nodes in either one, or both.
    Either,
    /// Nodes in the first that aren't in the second.
    FirstOnly,
}

/// What happens to the nodes at the end.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Show {
    /// The rest turns gray.
    FadeRest,
    /// The rest isn't shown.
    HideRest,
    /// They get this color: red, green and blue.
    // Rust: projects saved before the app used American spelling still say "Colour".
    #[serde(alias = "Colour")]
    Color([u8; 3]),
}

/// What a filter works on.
#[derive(Clone, Copy)]
pub struct World<'a> {
    /// The nodes, their details and links.
    pub network: &'a Network,
    /// Nodes that aren't in the version being looked at.
    pub absent: &'a [bool],
    /// The selected nodes: one, those in a folder, or none.
    pub selected: &'a [u32],
    /// Nodes with a pin.
    pub pinned: &'a [u32],
    /// Only the first this many links have a direction.
    pub directed: usize,
    /// Links lead from what's needed to what needs it, instead of the other way.
    pub reversed: bool,
    /// Which files have the text of each [`Search::question`]. Reading files takes
    /// too long to do here.
    pub answers: &'a HashMap<Search, Outcome>,
}

/// For each node, whether it's in a set. Or why there's no telling.
pub type Outcome = Result<Vec<bool>, String>;

/// What a filter does to the picture. Lists are empty when nothing changes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Effect {
    /// Whether each node is shown.
    pub shown: Vec<bool>,
    /// Whether each node keeps its color.
    pub bright: Vec<bool>,
}

impl Step {
    /// How many wires can lead into it.
    pub fn inputs(&self) -> usize {
        match self {
            Self::Data => 0,
            Self::Combine(_) => 2,
            _ => 1,
        }
    }

    /// Whether it's a place for settings: how nodes are arranged.
    pub fn is_settings(&self) -> bool {
        matches!(self, Self::Layout | Self::Timeline)
    }

    /// Whether it gives nodes more details.
    pub fn makes_columns(&self) -> bool {
        matches!(self, Self::Analyze(_) | Self::Table(_))
    }

    /// Whether one input takes any number of wires, for the nodes of all of them.
    pub fn takes_many(&self) -> bool {
        matches!(self, Self::Show(_) | Self::Appearance(_)) || self.is_settings()
    }

    /// Whether everything that comes in goes out again.
    pub fn is_passing(&self) -> bool {
        match self {
            Self::Analyze(_) | Self::Table(_) | Self::Appearance(_) => true,
            Self::Link(_) | Self::History(_) => true,
            Self::Where(test) => test.tests().all(Where::is_open),
            Self::Folder(path) => path.is_empty(),
            step => step.is_settings(),
        }
    }

    /// Whether other nodes can come out than went in. Only then does it make sense to give
    /// them a color.
    pub fn can_color(&self) -> bool {
        match self {
            // Even if there's nothing to look for yet, so that the choice is always there.
            Self::Where(_) | Self::Folder(_) => true,
            // Results have a color of their own.
            Self::Data | Self::Show(_) => false,
            step => !step.is_passing(),
        }
    }

    /// Whether anything comes out. Any number of wires can leave from there.
    pub fn has_output(&self) -> bool {
        !matches!(self, Self::Show(_))
    }
}

impl Search {
    /// What to look for, whichever files are kept then. `None` if it's nothing.
    pub fn question(&self) -> Option<Self> {
        let not = false;
        (!self.text.is_empty()).then(|| Self {
            not,
            ..self.clone()
        })
    }

    /// Drop the files without the text, or those with it.
    fn keep(&self, world: &World, mut nodes: Vec<bool>) -> Outcome {
        let Some(question) = self.question() else {
            return Ok(nodes);
        };
        let answer = world.answers.get(&question);
        let found = answer.ok_or("Not searched yet")?.as_ref();
        let all = nodes.iter_mut().zip(found.map_err(String::clone)?);
        all.for_each(|(is_in, has_it)| *is_in = *is_in && *has_it != self.not);
        Ok(nodes)
    }
}

impl Default for Where {
    fn default() -> Self {
        Self {
            field: Field::Name,
            test: Test::Contains,
            value: String::new(),
            not: false,
            more: Vec::new(),
            any: false,
        }
    }
}

impl Filter {
    /// One that does nothing yet: everything goes straight to the end.
    pub fn new() -> Self {
        let place = |x, step| Placed::new([x, 0.0], step);
        Self {
            tools: vec![
                place(0.0, Step::Data),
                place(260.0, Step::Show(Show::FadeRest)),
            ],
            wires: vec![Wire {
                from: 0,
                to: 1,
                input: 0,
            }],
        }
    }

    /// The usual one to begin with: it filters nothing yet either, but has tools for
    /// how nodes are arranged and look.
    pub fn usual() -> Self {
        let mut filter = Self::new();
        filter.add_settings();
        filter
    }

    /// Put tools for settings right after the start, unless some are there. For
    /// filters from before there were such tools, too.
    pub fn add_settings(&mut self) {
        let is_start = |b: &Placed| b.step == Step::Data;
        let Some(start) = self.tools.iter().position(is_start) else {
            return;
        };
        if self.tools.iter().any(|b| b.step.is_settings()) {
            return;
        }
        let [x, y] = self.tools[start].at;
        for (i, b) in self.tools.iter_mut().enumerate() {
            if i != start && b.at[0] >= x {
                b.at[0] += SETTINGS_ROOM;
            }
        }
        let arrange = self.tools.len();
        let look = Step::Appearance(Appearance::first());
        for (step, right) in [(Step::Layout, 240.0), (look, 480.0)] {
            let at = [x + right, y];
            self.tools.push(Placed::new(at, step));
        }
        for wire in self.wires.iter_mut().filter(|w| w.from == start) {
            wire.from = arrange + 1;
        }
        for from in [start, arrange] {
            let to = if from == start { arrange } else { arrange + 1 };
            self.wires.push(Wire { from, to, input: 0 });
        }
    }

    /// Put a tool right after everything begins, before anything is left out.
    pub fn insert_first(&mut self, step: Step) {
        let is_start = |b: &Placed| b.step == Step::Data;
        let Some(start) = self.tools.iter().position(is_start) else {
            return;
        };
        let [x, y] = self.tools[start].at;
        for b in self.tools.iter_mut().filter(|b| b.at[0] > x) {
            b.at[0] += LINKER_ROOM;
        }
        let new = self.tools.len();
        self.tools.push(Placed::new([x + 240.0, y], step));
        // It takes over every wire that everything left by.
        for wire in &mut self.wires {
            if wire.from == start {
                wire.from = new;
            }
        }
        self.wires.push(Wire {
            from: start,
            to: new,
            input: 0,
        });
    }

    /// The same tools and wires, but those that are off do nothing. They keep their places in
    /// [`Filter::tools`].
    pub fn in_use(&self) -> Self {
        let mut filter = self.clone();
        for tool in filter.tools.iter_mut().filter(|t| t.off) {
            tool.color = None;
            tool.step = match tool.step {
                // Nothing comes from there.
                Step::Data => Step::These(These::default()),
                Step::Combine(_) => Step::Combine(Combine::Either),
                // Without a folder, this lets everything through.
                _ => Step::Folder(String::new()),
            };
        }
        filter
    }

    /// The systems whose history is asked for, by tools that something comes in to.
    pub fn histories(&self) -> Vec<&str> {
        let is_start = |i: &usize| self.tools[*i].step == Step::Data;
        let is_in_use = |i: usize| self.before(i).iter().any(is_start);
        let tools = self.tools.iter().enumerate();
        let histories = tools.filter_map(|(i, b)| match &b.step {
            Step::History(system) if is_in_use(i) => Some(system.as_str()),
            _ => None,
        });
        histories.collect()
    }

    /// Which tools make links, and between which nodes, or why one can't. Tools are
    /// numbered by their place in [`Filter::tools`]. `is_found` tells columns that an analysis
    /// added.
    pub fn makings(
        &self,
        world: &World,
        is_found: impl Fn(&str) -> bool,
    ) -> Vec<(usize, Result<Making, String>)> {
        let tools = self.tools.iter().enumerate();
        let linkers = tools.filter_map(|(i, b)| match &b.step {
            Step::Link(linker) => Some((i, linker)),
            _ => None,
        });
        let depths = self.depths();
        let mut linkers: Vec<(usize, &Linker)> = linkers.collect();
        // Rust: this keeps the order of equals.
        linkers.sort_by_key(|&(i, _)| depths[i]);
        // Most of the time everything goes in, and there's nothing to work out.
        let mut outcomes = None;
        let one = |(i, linker): (usize, &Linker)| {
            if !self.wires.iter().any(|w| w.to == i) {
                return (i, Err("Lead a wire here".into()));
            }
            if let Err(why) = self.can_come_before_links(i, &is_found) {
                return (i, Err(why.into()));
            }
            let within = if self.gets_everything(i) {
                None
            } else {
                let outcomes = outcomes.get_or_insert_with(|| self.evaluate(world));
                match &outcomes[i] {
                    Err(why) => return (i, Err(why.clone())),
                    Ok(nodes) => {
                        let is_all = nodes.iter().zip(world.absent).all(|(n, a)| n != a);
                        (!is_all).then(|| nodes.clone())
                    }
                }
            };
            let columns = &world.network.columns;
            let is_there = |name: &str| columns.iter().any(|c| c.name == name);
            let making = Making {
                is_complete: linker.columns().all(is_there),
                linker: linker.clone(),
                within,
            };
            (i, Ok(making))
        };
        linkers.into_iter().map(one).collect()
    }

    /// Every tool that leads to this one, directly or through others.
    fn before(&self, at: usize) -> Vec<usize> {
        let mut found = Vec::new();
        let mut open = vec![at];
        while let Some(at) = open.pop() {
            for wire in self.wires.iter().filter(|w| w.to == at) {
                if !found.contains(&wire.from) {
                    found.push(wire.from);
                    open.push(wire.from);
                }
            }
        }
        found
    }

    /// Whether every node gets to a tool, whatever the nodes are.
    pub fn gets_everything(&self, at: usize) -> bool {
        let wires: Vec<&Wire> = self.wires.iter().filter(|w| w.to == at).collect();
        wires.is_empty()
            || wires.iter().any(|w| match &self.tools[w.from].step {
                Step::Data => true,
                step => step.is_passing() && self.gets_everything(w.from),
            })
    }

    /// Links can't decide which links there are: that could go around in circles forever.
    fn can_come_before_links(
        &self,
        at: usize,
        is_found: &impl Fn(&str) -> bool,
    ) -> Result<(), &'static str> {
        for i in self.before(at) {
            match &self.tools[i].step {
                Step::Near(_) | Step::Grow(_) => {
                    return Err("A tool before it goes by links. Put this one first.");
                }
                Step::Where(all) => {
                    for test in all.tests() {
                        match &test.field {
                            Field::Links => {
                                return Err(
                                    "A filter before it goes by links. Put this one first.",
                                );
                            }
                            Field::Column(name) if is_found(name) => {
                                return Err(
                                    "A filter before it goes by what a tool found. Put this one first.",
                                );
                            }
                            _ => {}
                        }
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }

    /// Whether another wire from one tool to another would go around in a circle.
    pub fn would_loop(&self, from: usize, to: usize) -> bool {
        // It would if there's a way from `to` to `from` already.
        let mut seen = vec![false; self.tools.len()];
        let mut open = vec![to];
        while let Some(at) = open.pop() {
            if at == from {
                return true;
            }
            if !std::mem::replace(&mut seen[at], true) {
                open.extend(self.wires.iter().filter(|w| w.from == at).map(|w| w.to));
            }
        }
        false
    }

    /// Check one that came from a file, since anything can be in there.
    pub fn check(&self) -> Result<(), &'static str> {
        if self.tools.len() > MOST_TOOLES {
            return Err("it has too many tools");
        }
        if self.wires.len() > MOST_WIRES {
            return Err("it has too many wires");
        }
        if !self.tools.iter().flat_map(|b| b.at).all(f32::is_finite) {
            return Err("a tool is nowhere");
        }
        let mut so_far = Self {
            tools: self.tools.clone(),
            wires: Vec::new(),
        };
        for wire in &self.wires {
            let ends = (self.tools.get(wire.from), self.tools.get(wire.to));
            let (Some(from), Some(to)) = ends else {
                return Err("a wire leads nowhere");
            };
            if !from.step.has_output() || wire.input >= to.step.inputs() {
                return Err("a wire doesn't fit");
            }
            if so_far.wires.contains(wire) {
                return Err("a wire is there twice");
            }
            if so_far.would_loop(wire.from, wire.to) {
                return Err("its wires go around in a circle");
            }
            so_far.wires.push(*wire);
        }
        Ok(())
    }

    /// What comes out of each output of each tool. Tools at the end have what got there.
    /// Wires mustn't go around in a circle.
    pub fn evaluate(&self, world: &World) -> Vec<Outcome> {
        let mut done: Vec<Option<Outcome>> = vec![None; self.tools.len()];
        for i in 0..self.tools.len() {
            self.work_out(i, world, &mut done);
        }
        // Rust: `flatten` drops the `None`s, and by now there aren't any.
        done.into_iter().flatten().collect()
    }

    /// Work out one tool, after those it depends on.
    fn work_out(&self, i: usize, world: &World, done: &mut Vec<Option<Outcome>>) {
        if done[i].is_some() {
            return;
        }
        let step = &self.tools[i].step;
        let mut inputs: [Option<Vec<bool>>; 2] = [None, None];
        for (input, slot) in inputs.iter_mut().enumerate() {
            let mut is_waiting = false;
            for wire in &self.wires {
                if (wire.to, wire.input) != (i, input) {
                    continue;
                }
                self.work_out(wire.from, world, done);
                match (done[wire.from].as_ref(), &mut *slot) {
                    (Some(Ok(nodes)), None) => *slot = Some(nodes.clone()),
                    (Some(Ok(nodes)), Some(all)) => {
                        all.iter_mut().zip(nodes).for_each(|(a, b)| *a |= b);
                    }
                    // The tool it comes from says what's wrong.
                    _ => is_waiting = true,
                }
            }
            // Others that lead here can do without it.
            if is_waiting && slot.is_none() {
                done[i] = Some(Err("Waiting for the tool before it".into()));
                return;
            }
        }
        done[i] = Some(step.apply(world, inputs));
    }

    /// Whether there's something that nodes come from, and a result that gets any. Without
    /// both, there's nothing to see.
    pub fn has_result(&self) -> bool {
        let is_result = |i: usize| matches!(self.tools[i].step, Step::Show(_));
        let mut starts = self.tools.iter().filter(|t| t.step.inputs() == 0);
        starts.next().is_some() && self.wires.iter().any(|w| is_result(w.to))
    }

    /// How many tools come before each, at most.
    pub fn depths(&self) -> Vec<usize> {
        let mut depths = vec![0; self.tools.len()];
        // Each round gets at least one more tool right, and wires never go around.
        for _ in 0..self.tools.len() {
            let mut is_done = true;
            for wire in &self.wires {
                if depths[wire.to] <= depths[wire.from] {
                    depths[wire.to] = depths[wire.from] + 1;
                    is_done = false;
                }
            }
            if is_done {
                break;
            }
        }
        depths
    }

    /// Every tool that decides how nodes look, and which nodes, given what came out of each
    /// tool. Later ones go over earlier ones:
    ///
    /// - A tool goes over those that lead to it.
    /// - Of two that are side by side, the one with fewer nodes goes over the other. That's
    ///   the more particular one. With as many, it's the lower one.
    ///
    /// Tools are numbered by their place in [`Filter::tools`].
    pub fn looks<'a>(&self, outcomes: &'a [Outcome]) -> Vec<(usize, Appearance, &'a [bool])> {
        let look = |b: &Placed| {
            let color = match &b.step {
                Step::Appearance(look) => return Some(look.clone()),
                Step::Show(Show::Color(color)) => *color,
                step => b.color.filter(|_| step.can_color())?,
            };
            let (color, size) = (ColorBy::Custom(color), SizeBy::Same);
            Some(Appearance {
                color,
                size,
                ..Appearance::default()
            })
        };
        let tools = self.tools.iter().enumerate();
        let mut left: Vec<_> = tools
            .filter_map(|(i, b)| {
                let look = look(b).filter(|look| !look.is_same())?;
                let nodes = &outcomes[i].as_ref().ok()?[..];
                // Without a wire, nothing comes in.
                let is_wired = self.wires.iter().any(|w| w.to == i);
                is_wired.then_some((i, look, nodes))
            })
            .collect();
        let before: HashMap<usize, Vec<usize>> =
            left.iter().map(|l| (l.0, self.before(l.0))).collect();
        let count = |nodes: &[bool]| nodes.iter().filter(|is_in| **is_in).count();
        let counts: HashMap<usize, usize> = left.iter().map(|l| (l.0, count(l.2))).collect();
        // From the last one to the first: each time, one that leads to no other that's left.
        let mut order = Vec::new();
        while !left.is_empty() {
            let is_last = |i: usize| !left.iter().any(|l| before[&l.0].contains(&i));
            let last = (0..left.len()).filter(|&at| is_last(left[at].0));
            let last = last.min_by(|&a, &b| {
                let (a, b) = (left[a].0, left[b].0);
                let height = |i: usize| self.tools[i].at[1];
                let by_count = counts[&a].cmp(&counts[&b]);
                by_count
                    .then(height(b).total_cmp(&height(a)))
                    .then(b.cmp(&a))
            });
            // Wires never go around, so there always is one.
            let Some(last) = last else { break };
            order.push(left.remove(last));
        }
        order.reverse();
        order
    }

    /// Which nodes stay in the picture, given what came out of each tool.
    pub fn effect(&self, outcomes: &[Outcome]) -> Effect {
        let mut effect = Effect::default();
        let both = |all: &mut Vec<bool>, nodes: &[bool]| {
            if all.is_empty() {
                *all = nodes.to_vec();
            } else {
                all.iter_mut().zip(nodes).for_each(|(a, b)| *a &= b);
            }
        };
        for (placed, outcome) in self.tools.iter().zip(outcomes) {
            match (&placed.step, outcome) {
                (Step::Show(Show::FadeRest), Ok(nodes)) => both(&mut effect.bright, nodes),
                (Step::Show(Show::HideRest), Ok(nodes)) => both(&mut effect.shown, nodes),
                _ => {}
            }
        }
        effect
    }
}

impl Effect {
    /// Whether it changes anything for nodes that are in the version.
    pub fn is_nothing(&self, absent: &[bool]) -> bool {
        let is_all = |nodes: &[bool]| {
            nodes
                .iter()
                .zip(absent)
                .all(|(is_in, absent)| *is_in || *absent)
        };
        is_all(&self.shown) && is_all(&self.bright)
    }

    /// Whether a node is shown.
    pub fn shows(&self, node: u32) -> bool {
        self.shown.get(node as usize).copied().unwrap_or(true)
    }

    /// Whether a node is shown and keeps its color.
    pub fn passes(&self, node: u32) -> bool {
        self.shows(node) && self.bright.get(node as usize).copied().unwrap_or(true)
    }
}

impl Step {
    /// What comes out, given what comes in.
    fn apply(&self, world: &World, inputs: [Option<Vec<bool>>; 2]) -> Outcome {
        let everything = || -> Vec<bool> { world.absent.iter().map(|absent| !absent).collect() };
        let only = |nodes: &[u32]| {
            let mut set = vec![false; world.absent.len()];
            nodes.iter().for_each(|&n| set[n as usize] = true);
            set
        };
        let [first, second] = inputs;
        match self {
            Self::Data => Ok(everything()),
            Self::Folder(path) if path.is_empty() => Ok(first.unwrap_or_else(everything)),
            Self::Folder(path) => {
                let test = Where {
                    field: Field::Column("folder".into()),
                    test: Test::Within,
                    value: path.clone(),
                    ..Where::default()
                };
                test.keep(world, first.unwrap_or_else(everything))
            }
            Self::Where(test) => test.keep(world, first.unwrap_or_else(everything)),
            Self::Search(search) => search.keep(world, first.unwrap_or_else(everything)),
            Self::These(these) => {
                let names: HashSet<&str> = these.names.iter().map(String::as_str).collect();
                let mut nodes = first.unwrap_or_else(everything);
                let all = nodes.iter_mut().zip(&world.network.names);
                all.for_each(|(is_in, name)| *is_in &= names.contains(name.as_str()));
                Ok(nodes)
            }
            Self::Near(grow) => {
                let mut nodes = first.unwrap_or_else(everything);
                if !world.selected.is_empty() {
                    let near = grow.spread(world, &only(world.selected))?;
                    nodes
                        .iter_mut()
                        .zip(near)
                        .for_each(|(n, is_near)| *n &= is_near);
                }
                Ok(nodes)
            }
            Self::Grow(grow) => grow.spread(world, &first.unwrap_or_else(everything)),
            Self::Combine(how) => {
                // With only one wire, there's nothing to combine it with yet.
                let (a, b) = match (first, second) {
                    (Some(a), Some(b)) => (a, b),
                    (one, other) => return Ok(one.or(other).unwrap_or_else(everything)),
                };
                let join = |(a, b): (bool, bool)| match how {
                    Combine::Both => a && b,
                    Combine::Either => a || b,
                    Combine::FirstOnly => a && !b,
                };
                Ok(a.into_iter().zip(b).map(join).collect())
            }
            Self::Invert => {
                let nodes = first.unwrap_or_else(everything);
                let rest = nodes.iter().zip(world.absent);
                Ok(rest.map(|(is_in, absent)| !is_in && !absent).collect())
            }
            Self::Appearance(_)
            | Self::Layout
            | Self::Timeline
            | Self::Analyze(_)
            | Self::Link(_)
            | Self::History(_)
            | Self::Table(_) => Ok(first.unwrap_or_else(everything)),
            Self::Show(_) => first.ok_or_else(|| "Lead a wire here".into()),
        }
    }
}

impl Where {
    /// All tests in the tool, beginning with its own.
    pub fn tests(&self) -> impl Iterator<Item = &Self> {
        std::iter::once(self).chain(&self.more)
    }

    /// Whether nothing was typed yet to compare with.
    fn is_open(&self) -> bool {
        self.compares() && self.value.trim().is_empty() && self.test != Test::Known
    }

    /// Whether there's something to compare with. Nodes are selected and pinned, or not.
    pub fn compares(&self) -> bool {
        !matches!(self.field, Field::Selected | Field::Pinned)
    }

    /// Drop the nodes that fail. Tests without a value yet don't count.
    fn keep(&self, world: &World, nodes: Vec<bool>) -> Outcome {
        let mut tests = self.tests().filter(|test| !test.is_open()).peekable();
        if !self.any || tests.peek().is_none() {
            return tests.try_fold(nodes, |nodes, test| test.keep_one(world, nodes));
        }
        let mut passed = vec![false; nodes.len()];
        for test in tests {
            let kept = test.keep_one(world, nodes.clone())?;
            passed.iter_mut().zip(kept).for_each(|(p, k)| *p |= k);
        }
        Ok(passed)
    }

    /// Drop the nodes that fail this one test.
    fn keep_one(&self, world: &World, mut nodes: Vec<bool>) -> Outcome {
        let network = world.network;
        let wanted = self.value.trim().to_lowercase();
        let mut keep = |passes: &dyn Fn(usize) -> bool| {
            for (i, is_in) in nodes.iter_mut().enumerate() {
                *is_in = *is_in && passes(i) != self.not;
            }
        };
        let values = match &self.field {
            Field::Selected | Field::Pinned => {
                let these = match self.field {
                    Field::Selected => world.selected,
                    _ => world.pinned,
                };
                let these: HashSet<u32> = these.iter().copied().collect();
                keep(&|i| these.contains(&(i as u32)));
                return Ok(nodes);
            }
            Field::Name => {
                let fits = self.text_test(network.names.iter().map(String::as_str), &wanted);
                keep(&|i| fits(&network.names[i]));
                return Ok(nodes);
            }
            Field::Links => {
                let number = read_number(&wanted, self.test)?;
                keep(&|i| self.fits_number(network.degree(i as u32) as f64, number));
                return Ok(nodes);
            }
            Field::Column(name) => match network.columns.iter().find(|c| c.name == *name) {
                Some(column) => &column.values,
                None => return Err(format!("There's no detail called {name}")),
            },
        };
        match values {
            Values::Text(values) => {
                let passes = values.map(self.text_test(values.different().iter(), &wanted));
                keep(&|i| passes[i]);
            }
            Values::Number(values) => {
                let number = read_number(&wanted, self.test)?;
                keep(&|i| values[i].is_some_and(|v| self.fits_number(v, number)));
            }
            Values::Time(values) => {
                let range = match self.test {
                    Test::Known => (0, 0),
                    _ => read_period(&wanted)
                        .ok_or("Type a date, like 2020, 2020-03 or 2020-03-04")?,
                };
                keep(&|i| values[i].is_some_and(|v| self.fits_time(v, range)));
            }
        }
        Ok(nodes)
    }

    /// The test for texts, given all of them.
    fn text_test<'a>(
        &self,
        mut texts: impl Iterator<Item = &'a str>,
        wanted: &str,
    ) -> impl Fn(&str) -> bool {
        // On some systems "Docs" and "docs" are two folders. Whoever picks one from a
        // list should get that one.
        let exact = self.value.trim();
        let is_exact =
            matches!(self.test, Test::Is | Test::Within) && texts.any(|t| self.fits_text(t, exact));
        move |text| match is_exact {
            true => self.fits_text(text, exact),
            false => self.fits_text(&text.to_lowercase(), wanted),
        }
    }

    fn fits_text(&self, text: &str, wanted: &str) -> bool {
        match self.test {
            Test::Is => text == wanted,
            Test::Contains => text.contains(wanted),
            Test::StartsWith => text.starts_with(wanted),
            Test::Within => match text.strip_prefix(wanted) {
                Some(rest) => rest.is_empty() || rest.starts_with('/') || wanted.ends_with('/'),
                None => false,
            },
            // From A to Z.
            Test::AtLeast => !text.is_empty() && text >= wanted,
            Test::AtMost => !text.is_empty() && text <= wanted,
            Test::Known => !text.is_empty(),
        }
    }

    fn fits_number(&self, number: f64, wanted: f64) -> bool {
        match self.test {
            Test::AtLeast => number >= wanted,
            Test::AtMost => number <= wanted,
            Test::Known => true,
            _ => number == wanted,
        }
    }

    /// `period` is when it starts, and when what comes after it does.
    fn fits_time(&self, time: i64, period: (i64, i64)) -> bool {
        match self.test {
            Test::AtLeast => time >= period.0,
            Test::AtMost => time < period.1,
            Test::Known => true,
            _ => (period.0..period.1).contains(&time),
        }
    }
}

/// Read a number as people type it.
fn read_number(text: &str, test: Test) -> Result<f64, String> {
    if test == Test::Known {
        return Ok(0.0);
    }
    let number = text.replace([',', ' '], "").parse::<f64>().ok();
    number
        .filter(|n| n.is_finite())
        .ok_or_else(|| "Type a number".into())
}

/// Read a year, a month, a day or a moment: when it starts, and when the next one does.
fn read_period(text: &str) -> Option<(i64, i64)> {
    let read = |text: &str| parse(text, DateOrder::MonthFirst);
    // Reading is for lower case, but the "T" before a time is a capital.
    if text.contains(':') {
        let start = read(&text.replace('t', "T"))?;
        return Some((start, start + 60));
    }
    if let Some(start) = read(&format!("{text}-01-01")) {
        let (year, _) = year_and_month(start);
        return Some((start, start_of_month(year + 1, 1)));
    }
    if let Some(start) = read(&format!("{text}-01")) {
        let (year, month) = year_and_month(start);
        let next = if month == 12 {
            (year + 1, 1)
        } else {
            (year, month + 1)
        };
        return Some((start, start_of_month(next.0, next.1)));
    }
    let start = read(text)?;
    Some((start, start + 86_400))
}

impl Grow {
    /// Follow links from some nodes.
    fn spread(&self, world: &World, from: &[bool]) -> Outcome {
        let graph = &world.network.graph;
        let toward = match self.along {
            Follow::Needs => Some(Toward::Needs),
            Follow::NeededBy => Some(Toward::NeededBy),
            Follow::Links => None,
        };
        if toward.is_some() && world.directed == 0 {
            return Err("These links have no direction".into());
        }
        let dependencies = Dependencies {
            graph,
            links: world.directed,
            reversed: world.reversed,
        };
        let mut found = from.to_vec();
        let nodes = 0..graph.node_count();
        let mut edge: Vec<u32> = nodes.filter(|&n| from[n as usize]).collect();
        let mut step = 0;
        while !edge.is_empty() && (self.steps == 0 || step < self.steps) {
            let mut next = Vec::new();
            let mut visit = |node: u32| {
                if !std::mem::replace(&mut found[node as usize], true) {
                    next.push(node);
                }
            };
            for &node in &edge {
                if let Some(toward) = toward {
                    dependencies.next(node, toward).for_each(&mut visit);
                } else {
                    let ends = graph.links();
                    let out = graph.outgoing(node).iter().map(|&l| ends[l as usize][1]);
                    let back = graph.incoming(node).iter().map(|&l| ends[l as usize][0]);
                    out.chain(back).for_each(&mut visit);
                }
            }
            edge = next;
            step += 1;
        }
        if !self.keep {
            found.iter_mut().zip(from).for_each(|(f, was)| *f &= !was);
        }
        Ok(found)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::LazyLock;

    use da_core::Graph;
    use da_core::network::Column;

    use super::*;

    /// app needs lib and util, lib needs util, and test needs app. "odd" is alone.
    fn network() -> Network {
        let names = ["src/app", "src/lib", "src/util", "test/all", "odd"].map(String::from);
        let links = vec![[0, 1], [0, 2], [1, 2], [3, 0]];
        let day = |text| parse(text, DateOrder::MonthFirst);
        let column = |name: &str, values| Column {
            name: name.into(),
            values,
        };
        Network {
            graph: Graph::new(5, links).unwrap(),
            names: names.to_vec(),
            strength: vec![1.0; 4],
            columns: vec![
                column(
                    "kind",
                    Values::Text(vec!["Code", "code", "code", "test", ""].into()),
                ),
                column(
                    "lines",
                    Values::Number(vec![Some(10.0), Some(200.0), Some(30.0), Some(-1.0), None]),
                ),
                column(
                    "changed",
                    Values::Time(vec![
                        day("2020-01-01"),
                        day("2020-12-31T23:59:59"),
                        day("2021-03-04T10:30:00"),
                        None,
                        day("2019-12-31T23:59:59"),
                    ]),
                ),
            ],
        }
    }

    static NO_ANSWERS: LazyLock<HashMap<Search, Outcome>> = LazyLock::new(HashMap::new);

    fn world(network: &Network) -> World<'_> {
        World {
            answers: &NO_ANSWERS,
            network,
            absent: &[false; 5],
            selected: &[1],
            pinned: &[2, 4],
            directed: 4,
            reversed: false,
        }
    }

    #[test]
    fn nodes_go_through_tools_that_are_off() {
        let network = network();
        let place = |step| Placed::new([0.0; 2], step);
        let only = Step::These(These {
            what: "one".into(),
            names: vec!["odd".into()],
        });
        let wire = |from, to| Wire { from, to, input: 0 };
        let mut filter = Filter {
            tools: vec![
                place(Step::Data),
                place(only),
                place(Step::Invert),
                place(Step::Show(Show::HideRest)),
            ],
            wires: vec![wire(0, 1), wire(1, 2), wire(2, 3)],
        };
        filter.tools[1].color = Some([1, 2, 3]);
        let shown = |filter: &Filter| {
            let filter = filter.in_use();
            let effect = filter.effect(&filter.evaluate(&world(&network)));
            (filter.has_result(), effect.shown)
        };
        assert_eq!(shown(&filter), (true, vec![true, true, true, true, false]));
        filter.tools[2].off = true;
        assert_eq!(
            shown(&filter),
            (true, vec![false, false, false, false, true])
        );
        filter.tools[1].off = true;
        assert_eq!(shown(&filter), (true, vec![true; 5]));
        assert_eq!(filter.in_use().tools[1].color, None);

        // Without a beginning or an end, there's nothing to see.
        filter.tools[0].off = true;
        assert_eq!(shown(&filter), (false, vec![false; 5]));
        filter.tools[0].off = false;
        filter.tools[3].off = true;
        assert!(!shown(&filter).0);
        assert!(filter.check().is_ok());
    }

    #[test]
    fn links_come_from_what_is_wired_in() {
        let place = |step| Placed::new([0.0; 2], step);
        let wire = |from, to| Wire { from, to, input: 0 };
        let kind = |name: &str| {
            Step::Where(Where {
                field: Field::Column(name.into()),
                test: Test::Known,
                ..Where::default()
            })
        };
        let link = || Step::Link(Linker::File);
        let network = Network {
            graph: da_core::Graph::new(2, vec![]).unwrap(),
            names: vec!["a".into(), "b".into()],
            strength: vec![],
            columns: vec![da_core::Column {
                name: "kind".into(),
                values: Values::Text(vec!["x", ""].into()),
            }],
        };
        let world = World {
            network: &network,
            absent: &[false; 2],
            selected: &[],
            pinned: &[],
            directed: 0,
            reversed: false,
            answers: &HashMap::new(),
        };
        // From the start, by some step, to a tool that makes links.
        let within = |step| {
            let start = Step::Data;
            let filter = Filter {
                tools: vec![place(start), place(step), place(link())],
                wires: vec![wire(0, 1), wire(1, 2)],
            };
            let makings = filter.makings(&world, |name| name == "found");
            let (_, last) = makings.into_iter().find(|(i, _)| *i == 2).unwrap();
            last.map(|m| m.within)
        };
        assert_eq!(within(Step::Layout), Ok(None));
        assert_eq!(within(link()), Ok(None));
        assert_eq!(within(kind("kind")), Ok(Some(vec![true, false])));
        // These would go around in circles.
        assert!(within(kind("found")).is_err());
        let grow = Grow {
            along: Follow::Links,
            steps: 1,
            keep: true,
        };
        assert!(within(Step::Grow(grow)).is_err());

        // Without a wire, it does nothing.
        let mut filter = Filter::usual();
        filter.tools.push(place(link()));
        assert!(filter.makings(&world, |_| false)[0].1.is_err());

        // The one put in last comes first, and everything goes through both.
        let mut filter = Filter::usual();
        filter.insert_first(Step::Link(Linker::Imports));
        filter.insert_first(Step::Link(Linker::File));
        filter.insert_first(Step::History("Git".into()));
        assert_eq!(filter.check(), Ok(()));
        let made = filter.makings(&world, |_| false);
        let made: Vec<Linker> = made.into_iter().map(|(_, m)| m.unwrap().linker).collect();
        assert_eq!(made, [Linker::File, Linker::Imports]);
        // It counts for as long as something comes in.
        assert_eq!(filter.histories(), ["Git"]);
        let git = filter.tools.len() - 1;
        filter.wires.retain(|w| w.to != git);
        assert!(filter.histories().is_empty());
    }

    #[test]
    fn keeps_files_with_text_in_them() {
        let network = network();
        let search = |text: &str, not| Search {
            text: text.into(),
            not,
            ..Search::default()
        };
        let has_it = vec![true, false, true, false, false];
        let answers = HashMap::from([
            (search("a", false), Ok(has_it)),
            (search("(", false), Err("No".to_string())),
        ]);
        let world = World {
            answers: &answers,
            absent: &[true, false, false, false, false],
            ..world(&network)
        };
        let run = |text, not| run(&[Step::Search(search(text, not))], &world);
        assert_eq!(run("a", false), Ok(vec![2]));
        assert_eq!(run("a", true), Ok(vec![1, 3, 4]));
        assert_eq!(run("", true), Ok(vec![1, 2, 3, 4]));
        assert_eq!(run("(", true), Err("No".into()));
        assert!(run("b", false).is_err());
    }

    /// The nodes that come out at the end of a row of tools.
    fn run(steps: &[Step], world: &World) -> Result<Vec<usize>, String> {
        let place = |step: &Step| Placed::new([0.0; 2], step.clone());
        let wire = |i: usize| Wire {
            from: i - 1,
            to: i,
            input: 0,
        };
        let filter = Filter {
            tools: steps.iter().map(place).collect(),
            wires: (1..steps.len()).map(wire).collect(),
        };
        filter.check().unwrap();
        let last = filter.evaluate(world).pop().unwrap()?;
        Ok((0..last.len()).filter(|&i| last[i]).collect())
    }

    /// Keeps what's selected, or what has a pin.
    fn only(field: Field) -> Step {
        Step::Where(Where {
            field,
            ..Where::default()
        })
    }

    fn column(name: &str, test: Test, value: &str) -> Where {
        Where {
            field: Field::Column(name.into()),
            test,
            value: value.into(),
            not: false,
            ..Where::default()
        }
    }

    #[test]
    fn tests_every_kind_of_detail() {
        let network = network();
        let world = world(&network);
        let run = |test: Where| run(&[Step::Where(test)], &world);
        let ok = |nodes: &[usize]| Ok(nodes.to_vec());
        use Test::*;
        assert_eq!(run(column("kind", Is, "CODE")), ok(&[0, 1, 2]));
        assert_eq!(run(column("kind", Known, "")), ok(&[0, 1, 2, 3]));
        assert_eq!(run(column("lines", AtLeast, "30")), ok(&[1, 2]));
        assert_eq!(run(column("lines", AtMost, "10")), ok(&[0, 3]));
        assert_eq!(run(column("lines", Is, "200")), ok(&[1]));
        assert_eq!(run(column("changed", Is, "2020")), ok(&[0, 1]));
        assert_eq!(run(column("changed", Is, "2020-12")), ok(&[1]));
        assert_eq!(run(column("changed", AtLeast, "2020-12-31")), ok(&[1, 2]));
        assert_eq!(run(column("changed", AtMost, "2020")), ok(&[0, 1, 4]));
        assert_eq!(run(column("changed", Is, "2021-03-04 10:30")), ok(&[2]));
        let by = |field, test, value: &str, not| Where {
            field,
            test,
            value: value.into(),
            not,
            ..Where::default()
        };
        assert_eq!(
            run(by(Field::Name, StartsWith, "SRC/", false)),
            ok(&[0, 1, 2])
        );
        assert_eq!(run(by(Field::Name, Contains, "l", true)), ok(&[0, 4]));
        assert_eq!(run(by(Field::Links, AtLeast, "3", false)), ok(&[0]));
        // Not filled in yet.
        assert_eq!(run(column("lines", AtLeast, " ")), ok(&[0, 1, 2, 3, 4]));
        // Nodes without a value fail, so they're among the rest.
        let not = Where {
            not: true,
            ..column("lines", AtLeast, "30")
        };
        assert_eq!(run(not), ok(&[0, 3, 4]));
        for bad in [
            column("lines", Is, "many"),
            column("changed", Is, "soon"),
            column("changed", Is, "2020-13"),
            column("gone", Is, "x"),
        ] {
            assert!(run(bad.clone()).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn finds_what_is_inside_a_folder() {
        let folders = ["src", "src/ui", "src-old", "Src/ui", "(top)"].map(String::from);
        let mut network = network();
        network.columns[0].values = Values::Text(folders.to_vec().into());
        let world = world(&network);
        let run = |test, value| run(&[Step::Where(column("kind", test, value))], &world);
        assert_eq!(run(Test::Within, "src"), Ok(vec![0, 1]));
        assert_eq!(run(Test::Within, "src/"), Ok(vec![1]));
        assert_eq!(run(Test::Within, "Src/ui"), Ok(vec![3]));
        // Nothing is spelled like this, so capitals don't matter.
        assert_eq!(run(Test::Within, "SRC"), Ok(vec![0, 1, 3]));
        assert_eq!(run(Test::Is, "src/ui"), Ok(vec![1]));

        // The tool for folders does the same, and lets everything through without one.
        network.columns[0].name = "folder".into();
        let world = self::world(&network);
        let run = |path: &str| self::run(&[Step::Folder(path.into())], &world);
        assert_eq!(run("src"), Ok(vec![0, 1]));
        assert_eq!(run(""), Ok(vec![0, 1, 2, 3, 4]));
        assert!(Step::Folder(String::new()).is_passing());
        assert!(!Step::Folder("src".into()).is_passing());
    }

    #[test]
    fn keeps_a_list_or_what_is_near() {
        let network = network();
        let world = world(&network);
        let these = Step::These(These {
            what: "circle".into(),
            names: ["src/app", "odd", "gone"].map(String::from).to_vec(),
        });
        assert_eq!(run(std::slice::from_ref(&these), &world), Ok(vec![0, 4]));
        let near = |along| {
            Step::Near(Grow {
                along,
                steps: 0,
                keep: true,
            })
        };
        assert_eq!(run(&[near(Follow::NeededBy)], &world), Ok(vec![0, 1, 3]));
        assert_eq!(run(&[these, near(Follow::NeededBy)], &world), Ok(vec![0]));
        // Several can be selected, and then it's about all of them.
        let both = World {
            selected: &[1, 3],
            ..world
        };
        let alone: Vec<Vec<usize>> = [1, 3]
            .map(|n| {
                let selected = &[n][..];
                run(&[near(Follow::Needs)], &World { selected, ..world }).unwrap()
            })
            .to_vec();
        let mut together = alone.concat();
        together.sort_unstable();
        together.dedup();
        assert_eq!(run(&[near(Follow::Needs)], &both), Ok(together));
        let nobody = World {
            selected: &[],
            ..world
        };
        assert_eq!(
            run(&[near(Follow::Needs)], &nobody),
            Ok(vec![0, 1, 2, 3, 4])
        );
    }

    #[test]
    fn follows_links() {
        let network = network();
        let world = world(&network);
        let grow = |along, steps, keep| Step::Grow(Grow { along, steps, keep });
        let from = |world: &World, step| run(&[only(Field::Selected), step], world);
        assert_eq!(from(&world, grow(Follow::Needs, 0, true)), Ok(vec![1, 2]));
        assert_eq!(
            from(&world, grow(Follow::NeededBy, 0, false)),
            Ok(vec![0, 3])
        );
        assert_eq!(from(&world, grow(Follow::NeededBy, 1, false)), Ok(vec![0]));
        assert_eq!(
            from(&world, grow(Follow::Links, 1, true)),
            Ok(vec![0, 1, 2])
        );
        let reversed = World {
            reversed: true,
            ..world
        };
        assert_eq!(from(&reversed, grow(Follow::Needs, 1, false)), Ok(vec![0]));
        let undirected = World {
            directed: 0,
            ..world
        };
        assert!(from(&undirected, grow(Follow::Needs, 0, true)).is_err());
        assert_eq!(
            from(&undirected, grow(Follow::Links, 0, true)),
            Ok(vec![0, 1, 2, 3])
        );
        let nobody = World {
            selected: &[],
            ..world
        };
        assert_eq!(from(&nobody, Step::Invert), Ok(vec![0, 1, 2, 3, 4]));
    }

    #[test]
    fn leaves_out_nodes_of_other_versions() {
        let network = network();
        let world = World {
            absent: &[false, false, false, false, true],
            ..world(&network)
        };
        assert_eq!(run(&[Step::Data], &world), Ok(vec![0, 1, 2, 3]));
        assert_eq!(
            run(&[only(Field::Selected), Step::Invert], &world),
            Ok(vec![0, 2, 3])
        );
    }

    /// The example from the guide: what a change to `lib` could reach, without tests.
    fn example(show: Show) -> Filter {
        let place = |step| Placed::new([0.0; 2], step);
        let named = |value: &str| {
            Step::Where(Where {
                test: Test::StartsWith,
                value: value.into(),
                ..Where::default()
            })
        };
        let wire = |from, to, input| Wire { from, to, input };
        Filter {
            tools: vec![
                place(Step::Show(show)),
                place(named("src/lib")),
                place(Step::Grow(Grow {
                    along: Follow::NeededBy,
                    steps: 0,
                    keep: true,
                })),
                place(named("test/")),
                place(Step::Combine(Combine::FirstOnly)),
            ],
            wires: vec![wire(4, 0, 0), wire(1, 2, 0), wire(2, 4, 0), wire(3, 4, 1)],
        }
    }

    #[test]
    fn a_tool_can_have_several_tests() {
        let network = network();
        let world = world(&network);
        let test = |test, value: &str, not| Where {
            test,
            value: value.into(),
            not,
            ..Where::default()
        };
        let kept = |test: Where| -> Vec<&str> {
            let nodes = Step::Where(test).apply(&world, [None, None]).unwrap();
            let names = network.names.iter().zip(nodes);
            names.filter(|(_, n)| *n).map(|(n, _)| &n[..]).collect()
        };
        let is_source = test(Test::StartsWith, "src/", false);
        let sources = kept(is_source.clone());
        assert!(sources.len() > 1 && sources.len() < network.names.len());
        // One of those, by its name.
        let one = test(Test::Is, sources[0], false);
        let but_one = Where {
            more: vec![test(Test::Is, sources[0], true)],
            ..is_source.clone()
        };
        assert_eq!(kept(but_one), sources[1..]);
        let either = |any| Where {
            more: vec![test(Test::Is, sources[1], false), Where::default()],
            any,
            ..one.clone()
        };
        assert_eq!(
            kept(either(true)),
            sources[..2],
            "the empty one doesn't count"
        );
        assert!(kept(either(false)).is_empty());
        let empty = Where {
            any: true,
            ..Where::default()
        };
        assert_eq!(
            kept(empty).len(),
            world.absent.iter().filter(|a| !**a).count()
        );
    }

    #[test]
    fn selected_and_pinned_nodes_can_be_kept() {
        let network = network();
        let world = world(&network);
        assert_eq!(run(&[only(Field::Selected)], &world), Ok(vec![1]));
        assert_eq!(run(&[only(Field::Pinned)], &world), Ok(vec![2, 4]));
        let either = Where {
            field: Field::Selected,
            more: vec![Where {
                field: Field::Pinned,
                ..Where::default()
            }],
            any: true,
            ..Where::default()
        };
        assert_eq!(run(&[Step::Where(either)], &world), Ok(vec![1, 2, 4]));
        let not = Where {
            field: Field::Pinned,
            not: true,
            ..Where::default()
        };
        assert_eq!(run(&[Step::Where(not)], &world), Ok(vec![0, 1, 3]));
        assert!(!only(Field::Selected).is_passing());
        assert!(Step::Where(Where::default()).is_passing());
    }

    /// Files that begin like this.
    fn begins(value: &str) -> Step {
        Step::Where(Where {
            test: Test::StartsWith,
            value: value.into(),
            ..Where::default()
        })
    }

    /// Gives what comes in a color.
    fn colored(color: u8) -> Step {
        Step::Appearance(Appearance {
            color: ColorBy::Custom([color, 0, 0]),
            size: SizeBy::Same,
            ..Appearance::default()
        })
    }

    /// The order in which tools give their colors, for these wires.
    fn order(steps: &[Step], wires: &[(usize, usize)]) -> Vec<usize> {
        let network = network();
        let place = |step: &Step| Placed::new([0.0; 2], step.clone());
        let wires = wires.iter().map(|&(from, to)| Wire { from, to, input: 0 });
        let filter = Filter {
            tools: steps.iter().map(place).collect(),
            wires: wires.collect(),
        };
        assert_eq!(filter.check(), Ok(()));
        let outcomes = filter.evaluate(&world(&network));
        filter.looks(&outcomes).iter().map(|l| l.0).collect()
    }

    #[test]
    fn the_more_particular_tool_decides_the_color() {
        let all = colored(1);
        // Side by side, wherever they are in the list and however many tools come before.
        let steps = [
            Step::Data,
            colored(3),
            Step::Layout,
            all.clone(),
            colored(2),
            begins("odd"),
            begins("src/"),
        ];
        let wires = [(0, 5), (5, 1), (0, 2), (2, 3), (0, 6), (6, 4)];
        assert_eq!(order(&steps, &wires), [3, 4, 1]);
        // In a row, the last one does, however many nodes it has.
        let grown = Step::Grow(Grow {
            along: Follow::Links,
            steps: 0,
            keep: true,
        });
        let steps = [
            Step::Data,
            begins("src/app"),
            colored(4),
            grown,
            all.clone(),
        ];
        assert_eq!(order(&steps, &[(0, 1), (1, 2), (2, 3), (3, 4)]), [2, 4]);
        // Several wires bring it the nodes of all of them.
        let steps = [Step::Data, begins("odd"), begins("src/"), colored(5)];
        let wires = [(0, 1), (0, 2), (1, 3), (2, 3)];
        assert_eq!(order(&steps, &wires), [3]);
        // Without a wire it does nothing, and neither does one that leaves things as they are.
        let same = Step::Appearance(Appearance::default());
        assert_eq!(order(&[Step::Data, colored(3), same], &[(0, 2)]), []);
        // With as many nodes, the lower one does.
        let mut filter = Filter::new();
        filter.tools.extend([
            Placed::new([0.0, 50.0], all.clone()),
            Placed::new([0.0, 10.0], all),
        ]);
        filter.wires = vec![2, 3]
            .into_iter()
            .map(|to| Wire {
                from: 0,
                to,
                input: 0,
            })
            .collect();
        let network = network();
        let outcomes = filter.evaluate(&world(&network));
        assert_eq!(filter.looks(&outcomes).last().unwrap().0, 2);
    }

    #[test]
    fn other_tools_give_colors_too() {
        let network = network();
        let mut filter = Filter::usual();
        filter.insert_first(Step::Folder("x".into()));
        filter.insert_first(begins("src/"));
        filter.tools.iter_mut().for_each(|b| b.color = Some([9; 3]));
        filter.tools[1].step = Step::Show(Show::Color([7; 3]));
        // As if every node came through.
        let outcomes = vec![Ok(vec![true; network.names.len()]); filter.tools.len()];
        let looks = filter.looks(&outcomes);
        let colors: Vec<&ColorBy> = looks.iter().map(|l| &l.1.color).collect();
        // Those that pass everything on can't have one, apart from the tool for that.
        let (folder, result) = (ColorBy::Custom([9; 3]), ColorBy::Custom([7; 3]));
        assert_eq!(colors, [&folder, &folder, &ColorBy::Nothing, &result]);
    }

    #[test]
    fn combines_sets_and_says_what_changes() {
        let network = network();
        let world = world(&network);
        let effect = |filter: &Filter| filter.effect(&filter.evaluate(&world));
        let expected = vec![true, true, false, false, false];

        let faded = effect(&example(Show::FadeRest));
        assert_eq!((&faded.bright, faded.shown.len()), (&expected, 0));
        assert!(faded.shows(2) && !faded.passes(2) && faded.passes(0));
        let hidden = effect(&example(Show::HideRest));
        assert_eq!((&hidden.shown, hidden.bright.len()), (&expected, 0));
        assert!(!hidden.shows(2));
        let colored = effect(&example(Show::Color([255, 0, 0])));
        assert!(colored.is_nothing(world.absent), "nothing is left out");

        for (how, nodes) in [(Combine::Both, 1), (Combine::Either, 3)] {
            let mut filter = example(Show::FadeRest);
            filter.tools[4].step = Step::Combine(how);
            let count = effect(&filter).bright.iter().filter(|b| **b).count();
            assert_eq!(count, nodes, "{how:?}");
        }

        // A tool that can't work changes nothing, rather than hiding everyone.
        let mut broken = example(Show::HideRest);
        broken.tools[1].step = Step::Where(column("gone", Test::Is, "x"));
        assert!(effect(&broken).is_nothing(world.absent));
        // Without its first tool, the result, or the wire to that, nothing arrives.
        assert!(!broken.has_result() && !Filter::default().has_result());
        assert!(Filter::new().has_result());
        let result = Step::Show(Show::FadeRest);
        for (start, end, is_there) in [
            (Step::Data, &result, true),
            (Step::Data, &Step::Invert, false),
            (Step::Invert, &result, false),
        ] {
            let mut two = broken.clone();
            two.tools.truncate(2);
            two.tools[0].step = start;
            two.tools[1].step = end.clone();
            two.wires = vec![Wire {
                from: 0,
                to: 1,
                input: 0,
            }];
            assert_eq!(two.has_result(), is_there);
            two.wires.clear();
            assert!(!two.has_result(), "the wire is gone");
        }
        assert!(effect(&Filter::new()).is_nothing(world.absent));
        assert!(effect(&Filter::default()).is_nothing(world.absent));
    }

    #[test]
    fn settings_let_everyone_through() {
        let network = network();
        let world = world(&network);
        let usual = Filter::usual();
        assert_eq!(usual.check(), Ok(()));
        let outcomes = usual.evaluate(&world);
        assert!(outcomes.iter().all(|o| *o == Ok(vec![true; 5])));
        assert!(usual.effect(&outcomes).is_nothing(world.absent));

        // An older filter keeps doing what it did, and gets them only once.
        let mut old = example(Show::FadeRest);
        let mut startless = old.clone();
        startless.add_settings();
        assert_eq!(startless, old);
        old.tools.push(Placed::new([0.0; 2], Step::Data));
        old.wires.push(Wire {
            from: 5,
            to: 1,
            input: 0,
        });
        let mut new = old.clone();
        new.add_settings();
        assert_eq!(new.check(), Ok(()));
        let effect = |f: &Filter| f.effect(&f.evaluate(&world));
        assert_eq!(effect(&new), effect(&old));
        assert_eq!(new.tools.len(), old.tools.len() + 2);
        let again = new.clone();
        new.add_settings();
        assert_eq!(new, again);
    }

    #[test]
    fn several_wires_add_up() {
        let network = network();
        let world = world(&network);
        let place = |step| Placed::new([0.0; 2], step);
        let wire = |from, to| Wire { from, to, input: 0 };
        let steps = [
            Step::Data,
            only(Field::Selected),
            only(Field::Pinned),
            Step::Show(Show::FadeRest),
        ];
        let filter = Filter {
            tools: steps.map(place).to_vec(),
            wires: vec![wire(0, 1), wire(0, 2), wire(1, 3), wire(2, 3)],
        };
        assert_eq!(filter.check(), Ok(()));
        let bright = filter.effect(&filter.evaluate(&world)).bright;
        assert_eq!(bright, [false, true, true, false, true]);
        // One that has nothing to pass on doesn't keep the others from it.
        let nobody = World {
            selected: &[],
            ..world
        };
        let bright = filter.effect(&filter.evaluate(&nobody)).bright;
        assert_eq!(bright, [false, false, true, false, true]);
    }

    #[test]
    fn refuses_what_makes_no_sense() {
        let good = example(Show::FadeRest);
        assert_eq!(good.check(), Ok(()));
        assert!(good.would_loop(0, 1) && good.would_loop(2, 1) && good.would_loop(1, 1));
        assert!(!good.would_loop(3, 1));
        let wire = |from, to, input| Wire { from, to, input };
        for bad in [
            wire(9, 0, 0),
            wire(1, 9, 0),
            wire(1, 3, 1),
            wire(0, 1, 0),
            good.wires[0],
            wire(4, 1, 0),
        ] {
            let mut filter = good.clone();
            filter.wires.push(bad);
            assert!(filter.check().is_err(), "{bad:?}");
        }
        let mut nowhere = good;
        nowhere.tools[0].at[1] = f32::NAN;
        assert!(nowhere.check().is_err());
    }

    #[test]
    fn follows_links_as_far_as_the_layers_do() {
        let planted = da_core::generate::Planted {
            nodes: 300,
            links: 450,
            ..Default::default()
        };
        let graph = planted.generate().unwrap().graph;
        let network = Network {
            names: vec![String::new(); 300],
            strength: vec![1.0; graph.links().len()],
            graph,
            columns: Vec::new(),
        };
        let links = network.graph.links().len();
        let dependencies = Dependencies {
            graph: &network.graph,
            links,
            reversed: true,
        };
        for (along, toward) in [
            (Follow::Needs, Toward::Needs),
            (Follow::NeededBy, Toward::NeededBy),
        ] {
            let grow = Step::Grow(Grow {
                along,
                steps: 0,
                keep: false,
            });
            for n in 0..300 {
                let world = World {
                    network: &network,
                    absent: &[false; 300],
                    selected: &[n],
                    pinned: &[],
                    directed: links,
                    reversed: true,
                    answers: &NO_ANSWERS,
                };
                let found = run(&[only(Field::Selected), grow.clone()], &world);
                let mut reach = dependencies.reach(n, toward);
                reach[n as usize] = false;
                let expected = (0..300).filter(|&i| reach[i]).collect();
                assert_eq!(found, Ok(expected));
            }
        }
    }
}
