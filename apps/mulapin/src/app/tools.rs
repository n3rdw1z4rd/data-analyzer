//! The node graph: tools that filter nodes, and the wires between them. What they mean
//! is up to [`da_analysis::filter`]; this draws them and applies the result.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

use da_analysis::extract::Convert;
use da_analysis::filter::{
    Analysis, Appearance, ColorBy, Combine, Conversion, Effect, Field, Filter, Follow, Grow,
    Outcome, Placed, Search, Show, SizeBy, Step, Test, These, Where, Wire, World,
};
use da_analysis::layers::Toward;
use da_analysis::linking::Linker;
use da_core::order::alphabetical;
use da_core::{Kind, Network, Summary, Values};
use eframe::egui::{self, emath::TSTransform};
use egui_snarl::ui::{
    AnyPins, BackgroundPattern, PinInfo, PinWireInfo, SnarlPin, SnarlStyle, SnarlViewer,
    SnarlWidget, WireLayer,
};
use egui_snarl::{InPin, InPinId, NodeId, OutPin, OutPinId, Snarl};

use super::analyses::{self, Listed, Nodes};
use super::histories;
use super::linkers;
use super::looks::{Controls, Looks, Wish};
use super::panel::closing_title;
use super::removing::Present;
use super::switching::switch;
use super::tidy::{snap, tidy};
use super::time::window;
use super::words::with_commas;
use super::work::{Tab, any_size};
use super::{App, scroll_both_ways};
use super::{details, older};
use crate::color::{COLORS, Paint};
use crate::dataset::Dataset;
use crate::links::{HAS_HISTORY, HAS_LINKS};

/// How far apart tools in a row are put.
const APART: f32 = 290.0;
/// About how much room most tools take.
const TOOL: egui::Vec2 = egui::vec2(250.0, 125.0);
/// Those with many settings take more.
const TALL_TOOL: egui::Vec2 = egui::vec2(345.0, 175.0);
/// Filters have their choices beside each other.
const FILTER_TOOL: egui::Vec2 = egui::vec2(380.0, 125.0);
/// The one that converts columns.
const TABLE_TOOL: egui::Vec2 = egui::vec2(480.0, 100.0);
/// The one with a list of folders.
const FOLDER_TOOL: egui::Vec2 = egui::vec2(380.0, 290.0);
/// Analyses list a few results.
const ANALYSIS_TOOL: egui::Vec2 = egui::vec2(345.0, 200.0);
/// The one that everything begins with.
const DATA_TOOL: egui::Vec2 = egui::vec2(230.0, 110.0);
/// Those with a timeline.
const WIDE_TOOL: egui::Vec2 = egui::vec2(545.0, 230.0);
/// The only sign in a project of tools for settings, which older ones don't have.
const HAS_SETTINGS: &str = "node graph has settings";
/// The same for analyses.
const HAS_ANALYSES: &str = "node graph has tools";
/// The same for the folders of a repository.
const HAS_FOLDERS: &str = "node graph has folders";
/// The same for tools that each decide how some nodes look.
pub(super) const HAS_APPEARANCE: &str = "node graph has appearance";
/// What a project says if tools are where someone put them.
const BY_HAND: &str = "node graph by hand";
/// Where a tool has its first dot on the left, from its corner.
const FIRST_DOT: egui::Vec2 = egui::vec2(12.0, 40.0);
/// Tools can grow by this much before they have to make room for each other.
const SLACK: f32 = 30.0;
/// What a project says if an analysis found something.
const FOUND: [(&str, Analysis); 4] = [
    ("communities", Analysis::Communities),
    ("key nodes 0", Analysis::KeyNodes),
    ("odd by", Analysis::Odd),
    ("layers 0", Analysis::Dependencies),
];
/// How much taller each further test makes a filter.
const MORE_ROOM: f32 = 75.0;
/// The same for each further column of a table tool.
const COLUMN_ROOM: f32 = 24.0;
/// How far apart the faint lines behind the tools are. A multiple of the grid that tools
/// snap to.
const GRID_LINES: f32 = 100.0;
/// How small the tools can get. Too small to read, but then dozens of them still fit.
const SMALLEST: f32 = 0.1;
/// Put tools in order again when their panel has grown or shrunk by this much since.
const RESIZED: f32 = 40.0;
/// With a change this large at once, the panel went to another side or fills the window.
const DOCKED: f32 = 150.0;
/// New tools have their size after this long.
const SETTLES: Duration = Duration::from_millis(400);
/// Changes within this time of each other are undone together.
const TOGETHER: Duration = Duration::from_millis(1_000);
/// Most changes that can be undone.
const MOST_UNDO: usize = 100;
/// Most values to choose from in a list.
const MOST_VALUES: usize = 40;

/// The tools, and what came of them.
pub(super) struct Tools {
    snarl: Snarl<Step>,
    /// The colors that tools give to the nodes they pass on.
    colors: HashMap<NodeId, [u8; 3]>,
    /// The tools that are drawn without their widest part.
    narrow: HashSet<NodeId>,
    /// The tools that are switched off.
    off: HashSet<NodeId>,
    /// How many nodes come out of each tool, or what's wrong with it.
    outcomes: HashMap<NodeId, Result<usize, String>>,
    /// The nodes that come out of each tool that looks inside files.
    passed: HashMap<NodeId, Vec<bool>>,
    /// Begin typing in the first of those when it's drawn next.
    focus_search: bool,
    /// What the outcomes were worked out from.
    from: Option<Basis>,
    /// How everything was before each change.
    undo: Vec<Before>,
    last: Filter,
    /// Unknown until everything has settled, after opening something or undoing.
    last_looks: Option<Looks>,
    changed: Instant,
    /// From places among the tools to places on screen.
    to_screen: TSTransform,
    canvas: egui::Rect,
    /// Nothing arrives at a result, so there's nothing to see.
    pub is_empty: bool,
    /// Zoom so that all tools are in view when they're drawn next.
    fit: bool,
    /// Something changed, so put them in order then, unless someone placed them by hand.
    untidy: bool,
    /// They were just opened, so they're kept in view while they get their sizes.
    following: bool,
    /// A new tool to move into view, without zooming, and since when.
    reveal: Option<(NodeId, Instant)>,
    /// Tools are where someone put them, so they're not to be tidied.
    by_hand: bool,
    /// How large each tool is, once it was drawn.
    sizes: HashMap<NodeId, egui::Vec2>,
    /// Where each of them is, among the tools.
    rects: HashMap<NodeId, egui::Rect>,
    /// How large they were when they were last brought into view.
    fitted: HashMap<NodeId, egui::Vec2>,
    /// How much room there was then.
    fitted_to: egui::Vec2,
    /// Where tools that are being dragged would be without the grid.
    loose: HashMap<NodeId, egui::Pos2>,
    /// Whether tools were placed by hand before that began.
    was_by_hand: bool,
    /// The wire that a tool is held over, which goes into it when it's let go.
    over_wire: Option<(OutPinId, InPinId)>,
    /// The wire that was right-clicked last, if that wasn't the background.
    wire_pressed: Option<(OutPinId, InPinId)>,
    /// Where lists in tools are on screen. Those scroll by themselves.
    lists: Vec<egui::Rect>,
    /// Where a menu was opened or a wire let go, among the tools. New tools go there.
    menu_at: egui::Pos2,
    /// The wire whose menu is open, and where that is on screen.
    wire_clicked: Option<(OutPinId, InPinId, egui::Pos2)>,
    /// Tools that only make sense for what's open, such as its languages.
    pub offers: Vec<Step>,
    /// The tools that decide colors, in the order of the layers of the app's `Paint`.
    pub painted: Vec<NodeId>,
}

/// Something chosen from the menu of a tool or wire.
enum Change {
    /// Put a tool into a wire.
    IntoWire(OutPinId, InPinId, Step),
    /// Put a tool after this one.
    Beside(NodeId, Step),
    /// Take out a wire.
    Cut(OutPinId, InPinId),
}

/// How the tools were before a change.
struct Before {
    filter: Filter,
    looks: Option<Looks>,
    by_hand: bool,
}

/// Something picked from a list elsewhere in the window, to see only that.
#[derive(Clone, Debug)]
pub(super) enum Pick {
    /// A folder's path.
    Folder(String),
    /// The column with communities, and one of them.
    Community(String, String),
    /// The names of nodes that all need each other.
    Circle(Vec<String>),
    /// The names of nodes that were selected together.
    Chosen(Vec<String>),
    /// What the selected node needs, or what needs it.
    Near(Toward),
}

/// What a list of nodes from a circle is called.
const CIRCLE: &str = "a circle";
/// The same for one that was selected.
const CHOSEN: &str = "a selection";

impl Pick {
    /// The tool that does the same.
    fn step(&self) -> Step {
        let column = |name: &str, test, value: &str| {
            Step::Where(Where {
                field: Field::Column(name.into()),
                test,
                value: value.into(),
                ..Where::default()
            })
        };
        match self {
            Self::Folder(path) => Step::Folder(path.clone()),
            Self::Community(name, community) => column(name, Test::Is, community),
            Self::Chosen(names) => Step::These(These {
                what: CHOSEN.into(),
                names: names.clone(),
            }),
            Self::Circle(names) => Step::These(These {
                what: CIRCLE.into(),
                names: names.clone(),
            }),
            Self::Near(toward) => Step::Near(Grow {
                along: match toward {
                    Toward::Needs => Follow::Needs,
                    Toward::NeededBy => Follow::NeededBy,
                },
                steps: 0,
                keep: true,
            }),
        }
    }

    /// Whether a tool is for this kind of thing, whichever one it is.
    fn is_kind(&self, step: &Step) -> bool {
        match (self.step(), step) {
            (Step::Where(a), Step::Where(b)) => {
                // One with more tests was made for something else.
                (&a.field, a.test, a.not, &a.more) == (&b.field, b.test, b.not, &b.more)
            }
            (Step::These(a), Step::These(b)) => a.what == b.what,
            (Step::Near(_), Step::Near(_)) | (Step::Folder(_), Step::Folder(_)) => true,
            _ => false,
        }
    }
}

/// Everything that outcomes depend on. If it's the same, so are they.
struct Basis {
    filter: Filter,
    network: Arc<Network>,
    absent: Vec<bool>,
    selected: Vec<u32>,
    pinned: Vec<u32>,
    directed: usize,
    reversed: bool,
    answers: Arc<HashMap<Search, Outcome>>,
}

impl Basis {
    fn is_same(&self, other: &Self) -> bool {
        // Comparing whole networks would take long, and a changed one is always new.
        Arc::ptr_eq(&self.network, &other.network)
            && Arc::ptr_eq(&self.answers, &other.answers)
            && same_logic(&self.filter, &other.filter)
            && from_the_top(&self.filter) == from_the_top(&other.filter)
            && self.absent == other.absent
            && (&self.selected, &self.pinned) == (&other.selected, &other.pinned)
            && (self.directed, self.reversed) == (other.directed, other.reversed)
    }
}

/// The tools from the highest to the lowest. That can decide which of two gives a node its
/// color.
fn from_the_top(filter: &Filter) -> Vec<usize> {
    let mut order: Vec<usize> = (0..filter.tools.len()).collect();
    let height = |i: usize| filter.tools[i].at[1];
    order.sort_by(|&a, &b| height(a).total_cmp(&height(b)));
    order
}

/// Whether two filters do the same, wherever their tools are.
fn same_logic(a: &Filter, b: &Filter) -> bool {
    let is_same =
        |(a, b): (&Placed, &Placed)| (&a.step, a.color, a.off) == (&b.step, b.color, b.off);
    a.wires == b.wires
        && a.tools.len() == b.tools.len()
        && a.tools.iter().zip(&b.tools).all(is_same)
}

impl Default for Tools {
    fn default() -> Self {
        Self::new(Filter::usual())
    }
}

impl Tools {
    fn new(filter: Filter) -> Self {
        let snarl = to_snarl(&filter);
        Self {
            colors: colors_in(&snarl, &filter),
            narrow: those_in(&snarl, &filter, |b| b.narrow),
            off: those_in(&snarl, &filter, |b| b.off),
            snarl,
            outcomes: HashMap::new(),
            passed: HashMap::new(),
            focus_search: false,
            from: None,
            undo: Vec::new(),
            last: filter,
            last_looks: None,
            changed: Instant::now(),
            to_screen: TSTransform::IDENTITY,
            canvas: egui::Rect::ZERO,
            fit: true,
            untidy: false,
            following: true,
            reveal: None,
            by_hand: false,
            sizes: HashMap::new(),
            rects: HashMap::new(),
            fitted: HashMap::new(),
            fitted_to: egui::Vec2::ZERO,
            loose: HashMap::new(),
            was_by_hand: false,
            is_empty: false,
            over_wire: None,
            wire_pressed: None,
            lists: Vec::new(),
            menu_at: egui::Pos2::ZERO,
            wire_clicked: None,
            offers: Vec::new(),
            painted: Vec::new(),
        }
    }

    /// How the tool makes nodes look that gets all of them. Others change some of them on
    /// purpose, so this is the one for analyses to change. It's added if there is none.
    pub fn first_look(&mut self) -> &mut Appearance {
        let (filter, ids) = self.filter();
        let filter = filter.in_use();
        let depths = filter.depths();
        let all = filter.tools.iter().enumerate();
        let first = all
            .filter_map(|(i, b)| match &b.step {
                Step::Appearance(look) => Some((i, look.is_same())),
                _ => None,
            })
            // Without a wire, it does nothing.
            .filter(|(i, _)| filter.wires.iter().any(|w| w.to == *i))
            .filter(|(i, _)| filter.gets_everything(*i))
            .min_by_key(|&(i, is_same)| (is_same, depths[i]));
        let id = match first {
            Some((i, _)) => ids[i],
            None => self.add_first(Step::Appearance(Appearance::first())),
        };
        match &mut self.snarl[id] {
            Step::Appearance(look) => look,
            _ => unreachable!("it was found or made as one"),
        }
    }

    /// Say how nodes look, for what's from before tools did.
    pub fn dress(&mut self, color: ColorBy, size: SizeBy) {
        let look = self.first_look();
        (look.color, look.size) = (color, size);
        self.settle();
    }

    /// The tools as they were saved. If they make no sense, the usual ones.
    pub fn restore(view: &BTreeMap<String, String>) -> Self {
        let filter = view.get("node graph").and_then(|text| older::read(text));
        let filter = filter.filter(|f| f.check().is_ok());
        let mut tools = match filter {
            None => Self::default(),
            Some(mut filter) => {
                if !view.contains_key(HAS_SETTINGS) {
                    filter.add_settings();
                }
                let mut tools = Self::new(filter);
                // Older projects don't say, so leave their tools alone.
                tools.by_hand = view.get(BY_HAND).is_none_or(|v| v != "false");
                // Unless some became other tools, which take more room than there was.
                let is_older = |text: &String| toml::from_str(text).ok() != older::read(text);
                tools.by_hand &= !view.get("node graph").is_some_and(is_older);
                tools
            }
        };
        if !view.contains_key(HAS_ANALYSES) {
            // What was found was about all nodes then, so these go first.
            let found = FOUND
                .iter()
                .rev()
                .filter(|(key, _)| view.contains_key(*key));
            for (_, analysis) in found {
                tools.add_first(Step::Analyze(*analysis));
            }
            tools.last = tools.filter().0;
        }
        if view.get("arrangement").is_some_and(|a| a == "axes") {
            // In older projects, x, y and z were in a tool of their own.
            tools.make_room(&Step::Layout);
            tools.last = tools.filter().0;
        }
        tools
    }

    /// Have a tool to choose a folder in, unless a project was saved without.
    pub fn have_folders(&mut self, view: &BTreeMap<String, String>) {
        let is_there = self.snarl.nodes().any(|s| matches!(s, Step::Folder(_)));
        if !is_there && !view.contains_key(HAS_FOLDERS) {
            self.add_first(Step::Folder(String::new()));
            self.settle();
        }
    }

    /// The tools with their colors, and which is which.
    pub fn filter(&self) -> (Filter, Vec<NodeId>) {
        let (mut filter, ids) = to_filter(&self.snarl);
        for (b, id) in filter.tools.iter_mut().zip(&ids) {
            b.color = self.colors.get(id).copied();
            b.narrow = self.narrow.contains(id);
            b.off = self.off.contains(id);
        }
        (filter, ids)
    }

    /// Write down the tools, unless they're as they always start.
    pub fn save(&self, put: &mut impl FnMut(&str, String)) {
        // Without any, there shouldn't be links when it's opened again.
        put(HAS_LINKS, "true".into());
        put(HAS_HISTORY, "true".into());
        put(HAS_APPEARANCE, "true".into());
        let (mut filter, _) = self.filter();
        if !self.by_hand {
            // Where they are then depends on the window, which is no change to save.
            filter.tools.iter_mut().for_each(|b| b.at = [0.0; 2]);
            if same_logic(&filter, &Filter::usual()) {
                return;
            }
        }
        if let Ok(text) = toml::to_string(&filter) {
            put("node graph", text);
            put(HAS_SETTINGS, "true".into());
            put(HAS_ANALYSES, "true".into());
            put(HAS_FOLDERS, "true".into());
            put(BY_HAND, self.by_hand.to_string());
        }
    }

    /// The tools for a file of their own. Where they are only counts if someone put them
    /// there.
    pub fn to_share(&self, put: &mut impl FnMut(&str, String)) -> Filter {
        let (mut filter, _) = self.filter();
        if !self.by_hand {
            filter.tools.iter_mut().for_each(|b| b.at = [0.0; 2]);
        }
        put(BY_HAND, self.by_hand.to_string());
        filter
    }

    /// Tools from such a file.
    pub fn shared(filter: Filter, settings: &BTreeMap<String, String>) -> Self {
        let mut tools = Self::new(filter);
        tools.by_hand = settings.get(BY_HAND).is_some_and(|v| v == "true");
        tools
    }

    /// Use other tools instead. Undoing that brings these back, with the settings `looks`.
    pub fn replace(&mut self, new: Self, looks: Option<Looks>) {
        self.last = self.filter().0;
        self.last_looks = looks;
        self.keep_for_undo();
        *self = Self {
            undo: std::mem::take(&mut self.undo),
            offers: std::mem::take(&mut self.offers),
            canvas: self.canvas,
            to_screen: self.to_screen,
            ..new
        };
    }

    /// Whether it's known what comes out of each tool.
    pub fn are_worked_out(&self) -> bool {
        self.from.is_some()
    }

    /// The filters right before the result, last one first, and where that is. Only
    /// results that leave nodes out count.
    fn last_filters(&self) -> (Vec<NodeId>, Option<NodeId>) {
        let is_end = |step: &Step| matches!(step, Step::Show(Show::FadeRest | Show::HideRest));
        let mut ends = self.snarl.nodes_ids_data();
        let end = ends.find(|(_, b)| is_end(&b.value)).map(|(id, _)| id);
        let before = |mut node| {
            // Tools that let everything through make no difference.
            loop {
                let wires = self.snarl.in_pin(InPinId { node, input: 0 }).remotes;
                // Where several come together, each decides only about a part.
                let [OutPinId { node: from, .. }] = wires[..] else {
                    return None;
                };
                node = from;
                let step = &self.snarl[node];
                // Without a folder, one can still be chosen there.
                if !step.is_passing() || matches!(step, Step::Folder(_)) {
                    break;
                }
            }
            let is_filter = matches!(
                self.snarl[node],
                Step::Where(_) | Step::Search(_) | Step::These(_) | Step::Near(_) | Step::Folder(_)
            );
            is_filter.then_some(node)
        };
        let filters = std::iter::successors(end.and_then(before), |&node| before(node));
        (filters.collect(), end)
    }

    /// Whether something picked from a list is one of the last filters.
    pub fn is_picked(&self, pick: &Pick) -> bool {
        let step = pick.step();
        let (filters, _) = self.last_filters();
        let mut filters = filters.iter().filter(|b| !self.off.contains(b));
        filters.any(|&b| self.snarl[b] == step)
    }

    /// The tool for a kind of thing, if there is one and it's in use.
    fn tool_for(&self, kind: &Pick) -> Option<&Step> {
        let (filters, _) = self.last_filters();
        let filters = filters.into_iter().filter(|b| !self.off.contains(b));
        let mut steps = filters.map(|b| &self.snarl[b]);
        steps.find(|step| kind.is_kind(step))
    }

    /// The folder that was picked.
    #[cfg(test)]
    pub fn picked_folder(&self) -> Option<&str> {
        match self.tool_for(&Pick::Folder(String::new()))? {
            Step::Folder(path) => Some(path).filter(|p| !p.is_empty()).map(String::as_str),
            _ => None,
        }
    }

    /// The nodes of the circle that was picked.
    pub fn picked_circle(&self) -> Option<&[String]> {
        match self.tool_for(&Pick::Circle(Vec::new()))? {
            Step::These(these) => Some(&these.names),
            _ => None,
        }
    }

    /// Filter by something picked from a list: change the tool for that kind of thing,
    /// or add one. Picking the same again takes it out.
    pub fn pick(&mut self, pick: &Pick) {
        if self.is_picked(pick) {
            self.unpick(pick);
            return;
        }
        let step = pick.step();
        let (filters, end) = self.last_filters();
        if let Some(&old) = filters.iter().find(|&&b| pick.is_kind(&self.snarl[b])) {
            self.snarl[old] = step;
            self.off.remove(&old);
            return;
        }
        let end = end.unwrap_or_else(|| {
            let tools = self.snarl.nodes_pos().map(|(at, _)| at.y);
            let below = tools.reduce(f32::max).map_or(0.0, |y| y + TOOL.y + 25.0);
            let at = egui::pos2(APART, below);
            self.snarl.insert_node(at, Step::Show(Show::FadeRest))
        });
        self.insert_before(end, step);
    }

    /// Take out the tool for this kind of thing. The one for folders stays, for the next.
    pub fn unpick(&mut self, pick: &Pick) {
        let (filters, _) = self.last_filters();
        let found = filters.into_iter().find(|&b| pick.is_kind(&self.snarl[b]));
        let Some(node) = found else { return };
        match &mut self.snarl[node] {
            Step::Folder(path) => path.clear(),
            _ => self.take_out(node),
        }
    }

    /// Put a tool right before another one. It takes over all wires that led there.
    fn insert_before(&mut self, end: NodeId, step: Step) -> NodeId {
        let input = |node| InPinId { node, input: 0 };
        let at = self.snarl.get_node_info(end).map(|b| b.pos);
        let at = at.unwrap_or(egui::Pos2::ZERO);
        let wires = self.snarl.in_pin(input(end)).remotes;
        let width = step_width(&step);
        let node = self.snarl.insert_node(at, step);
        if let Some(end) = self.snarl.get_node_info_mut(end) {
            end.pos.x += width;
        }
        for wire in wires {
            self.snarl.disconnect(wire, input(end));
            self.snarl.connect(wire, input(node));
        }
        self.snarl.connect(OutPinId { node, output: 0 }, input(end));
        self.untidy = true;
        node
    }

    /// Put a tool into the wire between `from` and `to`. Without `to`, it takes over every
    /// wire that leaves there.
    fn inject(&mut self, from: OutPinId, to: Option<InPinId>, step: Step) {
        let targets = match to {
            Some(to) => vec![to],
            None => self.snarl.out_pin(from).remotes,
        };
        let Some(at) = self.make_way(from, &targets, &step) else {
            return;
        };
        let node = self.snarl.insert_node(at, step);
        self.lead_through(node, from, targets);
    }

    /// Put a tool that's there already into a wire.
    fn move_into(&mut self, node: NodeId, from: OutPinId, to: InPinId) {
        let step = self.snarl[node].clone();
        let Some(at) = self.make_way(from, &[to], &step) else {
            return;
        };
        if let Some(b) = self.snarl.get_node_info_mut(node) {
            b.pos = at;
        }
        self.lead_through(node, from, vec![to]);
    }

    /// Have wires from one tool to others go through this one.
    fn lead_through(&mut self, node: NodeId, from: OutPinId, targets: Vec<InPinId>) {
        for to in targets {
            self.snarl.disconnect(from, to);
            self.snarl.connect(OutPinId { node, output: 0 }, to);
        }
        self.snarl.connect(from, InPinId { node, input: 0 });
        self.untidy = true;
    }

    /// The wire that a tool is over, if it isn't on one yet and could be. `pin` tells where
    /// wires begin and end.
    fn wire_under(
        &self,
        node: NodeId,
        pin: impl Fn(AnyPin) -> Option<egui::Pos2>,
    ) -> Option<(OutPinId, InPinId)> {
        let step = self.snarl.get_node(node)?;
        let is_wired = |(from, to): (OutPinId, InPinId)| from.node == node || to.node == node;
        if step.inputs() == 0 || !step.has_output() || self.snarl.wires().any(is_wired) {
            return None;
        }
        // Close is enough, as the grid may keep it from touching.
        let area =
            egui::Rect::from_min_size(self.snarl.get_node_info(node)?.pos, self.size_of(node))
                .expand(CLOSE);
        let over = self.snarl.wires().filter_map(|(from, to)| {
            let (a, b) = (pin(AnyPin::Out(from))?, pin(AnyPin::In(to))?);
            let points = curve(a, b).into_iter().filter(|p| area.contains(*p));
            let nearest = points.map(|p| p.distance(area.center())).reduce(f32::min)?;
            Some((nearest, (from, to)))
        });
        over.min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, wire)| wire)
    }

    /// The wire closest to a place that isn't in a tool, if it's within `reach`.
    fn wire_near(
        &self,
        at: egui::Pos2,
        reach: f32,
        pin: impl Fn(AnyPin) -> Option<egui::Pos2>,
    ) -> Option<(OutPinId, InPinId)> {
        let is_in = |(id, b): (NodeId, &egui_snarl::Node<Step>)| {
            egui::Rect::from_min_size(b.pos, self.size_of(id)).contains(at)
        };
        if self.snarl.nodes_ids_data().any(is_in) {
            return None;
        }
        let near = self.snarl.wires().filter_map(|(from, to)| {
            let points = curve(pin(AnyPin::Out(from))?, pin(AnyPin::In(to))?);
            let parts = points.windows(2);
            let nearest = parts.map(|p| away(at, p[0], p[1])).reduce(f32::min)?;
            Some((nearest, (from, to)))
        });
        let closest = near.min_by(|a, b| a.0.total_cmp(&b.0));
        closest
            .filter(|(away, _)| *away <= reach)
            .map(|(_, wire)| wire)
    }

    /// Where a tool goes that comes between one tool and others. Those move if there isn't
    /// room.
    fn make_way(&mut self, from: OutPinId, targets: &[InPinId], step: &Step) -> Option<egui::Pos2> {
        let info = |id| self.snarl.get_node_info(id);
        let (left, before) = info(from.node).map(|b| (b.pos, step_width(&b.value)))?;
        let next = targets.iter().filter_map(|to| info(to.node));
        let next = next.map(|b| b.pos).reduce(egui::Pos2::min);
        let mut at = left + egui::vec2(before, 0.0);
        match next {
            Some(next) if next.x > left.x => {
                // Move what comes after along, if there isn't room.
                let missing = at.x + step_width(step) - next.x;
                if missing > 0.0 {
                    let mut moved = self.after(from.node);
                    // Unless it's on another wire.
                    let reached: HashSet<NodeId> = targets
                        .iter()
                        .flat_map(|to| self.after(to.node).into_iter().chain([to.node]))
                        .collect();
                    moved.retain(|id| reached.contains(id));
                    for id in moved {
                        if let Some(b) = self.snarl.get_node_info_mut(id) {
                            b.pos.x += missing;
                        }
                    }
                }
            }
            // The wire goes back to the left, to the next row perhaps.
            Some(next) => at = snap(left + (next - left) / 2.0),
            None => {}
        }
        Some(at)
    }

    /// Put a tool after this one, or before it if nothing comes out of it.
    fn inject_beside(&mut self, node: NodeId, step: Step) {
        let has_output = match self.snarl.get_node(node) {
            Some(step) => step.has_output(),
            None => return,
        };
        if has_output {
            self.inject(OutPinId { node, output: 0 }, None, step);
        } else {
            self.insert_before(node, step);
        }
    }

    /// Do what was chosen from the menu of a tool or wire.
    fn change(&mut self, change: Change) {
        match change {
            Change::IntoWire(from, to, step) => self.inject(from, Some(to), step),
            Change::Beside(node, step) => self.inject_beside(node, step),
            Change::Cut(from, to) => {
                self.snarl.disconnect(from, to);
            }
        }
    }

    /// The menu of a wire that was right-clicked.
    fn wire_menu(&mut self, ui: &egui::Ui) {
        let Some((from, to, at)) = self.wire_clicked else {
            return;
        };
        let (mut open, mut chosen) = (true, None);
        egui::Popup::new(
            egui::Id::unique("wire menu"),
            ui.ctx().clone(),
            at,
            ui.layer_id(),
        )
        .kind(egui::PopupKind::Menu)
        .layout(egui::Layout::top_down_justified(egui::Align::Min))
        .style(egui::containers::menu::menu_style)
        .open_bool(&mut open)
        .show(|ui| {
            if let Some(step) = choose_injected(ui, &self.snarl, &self.offers) {
                chosen = Some(Change::IntoWire(from, to, step));
            }
            if ui.button("Delete").clicked() {
                chosen = Some(Change::Cut(from, to));
            }
        });
        if !open || chosen.is_some() {
            self.wire_clicked = None;
        }
        if let Some(change) = chosen {
            self.change(change);
        }
    }

    /// Notice changes, so they can be undone.
    fn remember(&mut self, filter: &Filter, looks: Option<Looks>) {
        let same_looks = self.last_looks.is_none() || looks == self.last_looks;
        if !same_logic(filter, &self.last) || !same_looks {
            let mut both = filter.tools.iter().zip(&self.last.tools);
            let is_switched = both.any(|(new, old)| new.off != old.off);
            // Typing a word is one change, but a new tool is always one of its own.
            let is_new = filter.tools.len() != self.last.tools.len()
                || filter.wires != self.last.wires
                || is_switched
                || self.changed.elapsed() > TOGETHER;
            if is_new {
                self.keep_for_undo();
            }
            self.changed = Instant::now();
        }
        self.last.clone_from(filter);
        self.last_looks = looks;
    }

    /// Remember how things were at the last look, to go back to.
    fn keep_for_undo(&mut self) {
        self.undo.push(Before {
            filter: self.last.clone(),
            looks: self.last_looks.clone(),
            by_hand: self.by_hand,
        });
        if self.undo.len() > MOST_UNDO {
            self.undo.remove(0);
        }
    }

    /// Put the tools in order, and keep them like that until one is moved.
    fn tidy_up(&mut self) {
        // Moves aren't noticed by themselves.
        self.last = self.filter().0;
        self.keep_for_undo();
        self.by_hand = false;
        self.untidy = true;
    }

    /// Leave the graph as large as it is from now on.
    pub fn stop_following(&mut self) {
        self.following = false;
    }

    /// How far the graph has to move for a new tool to be in view.
    fn way_to_new(&mut self) -> egui::Vec2 {
        // A tool needs a few frames to get its size.
        self.reveal.take_if(|(_, since)| since.elapsed() > SETTLES);
        let place = |(id, _): &(NodeId, Instant)| {
            let at = self.snarl.get_node_info(*id)?.pos;
            Some(egui::Rect::from_min_size(at, *self.sizes.get(id)?))
        };
        let Some(rect) = self.reveal.as_ref().and_then(place) else {
            return egui::Vec2::ZERO;
        };
        into_view(self.to_screen * rect, self.canvas)
    }

    /// About how large a tool is.
    fn size_of(&self, id: NodeId) -> egui::Vec2 {
        let known = self.sizes.get(&id).copied();
        known.unwrap_or_else(|| room_for(&self.snarl[id]))
    }

    /// Put the tools in order, unless someone did that by hand. The data stays where it is,
    /// and the others go around it.
    fn put_in_order(&mut self) {
        let (filter, ids) = self.filter();
        let sizes: Vec<egui::Vec2> = ids.iter().map(|id| self.size_of(*id)).collect();
        if !self.by_hand {
            let places = tidy(&sizes, &filter.depths(), self.canvas.size());
            let is_data = |id: &NodeId| self.snarl[*id] == Step::Data;
            let first = ids.iter().position(is_data).unwrap_or(0);
            let now = ids.get(first).and_then(|id| self.snarl.get_node_info(*id));
            let shift = now.map_or(egui::Vec2::ZERO, |b| snap(b.pos) - places[first]);
            for (id, at) in ids.iter().zip(places) {
                if let Some(b) = self.snarl.get_node_info_mut(*id) {
                    b.pos = at + shift;
                }
            }
        }
        self.fitted = ids.into_iter().zip(sizes).collect();
        self.fitted_to = self.canvas.size();
    }

    /// Keep tools on the grid while they're dragged. `before` is where they were drawn.
    /// Letting one go over a wire puts it in there.
    fn keep_on_grid(
        &mut self,
        before: &HashMap<NodeId, egui::Pos2>,
        is_held: bool,
        pin: impl Fn(AnyPin) -> Option<egui::Pos2>,
    ) {
        if self.loose.is_empty() {
            self.was_by_hand = self.by_hand;
        }
        for (id, old) in before {
            let Some(b) = self.snarl.get_node_info_mut(*id) else {
                continue;
            };
            if b.pos != *old {
                // Small steps add up here, or none would ever reach the next line.
                let loose = self.loose.entry(*id).or_insert(*old);
                *loose += b.pos - *old;
                b.pos = snap(*loose);
                self.by_hand = true;
            }
        }
        let mut dragged = self.loose.keys().copied();
        let one = dragged.next().filter(|_| self.loose.len() == 1);
        let wire = one.and_then(|node| Some((node, self.wire_under(node, pin)?)));
        self.over_wire = wire.map(|(_, wire)| wire).filter(|_| is_held);
        if is_held {
            return;
        }
        self.loose.clear();
        if let Some((node, (from, to))) = wire {
            self.move_into(node, from, to);
            // It has its place in the row now, so that can be tidied again.
            self.by_hand = self.was_by_hand;
        }
    }

    /// Take back the last change. Returns the settings to go back to.
    fn undo(&mut self) -> Option<Looks> {
        let Before {
            filter,
            looks,
            by_hand,
        } = self.undo.pop()?;
        self.by_hand = by_hand;
        self.untidy |= filter.tools.len() != self.last.tools.len();
        self.snarl = to_snarl(&filter);
        self.colors = colors_in(&self.snarl, &filter);
        self.narrow = those_in(&self.snarl, &filter, |b| b.narrow);
        self.off = those_in(&self.snarl, &filter, |b| b.off);
        self.wire_clicked = None;
        // Numbers of tools may stand for others now.
        self.sizes.clear();
        self.rects.clear();
        self.last = filter;
        // Going back is no change to undo.
        self.last_looks = None;
        looks
    }

    /// Put a tool right after the data, before anything is left out.
    pub fn add_first(&mut self, step: Step) -> NodeId {
        let mut tools = self.snarl.nodes_ids_data();
        let start = tools.find(|(_, b)| b.value == Step::Data);
        let Some((mut start, mut at)) = start.map(|(id, b)| (id, b.pos)) else {
            return self.add(step);
        };
        let mut from = OutPinId {
            node: start,
            output: 0,
        };
        // After those that make links, which shouldn't change with what's looked at. A
        // history comes before all of them.
        let is_history = matches!(step, Step::History(_));
        while let [to] = self.snarl.out_pin(from).remotes[..]
            && !is_history
            && matches!(self.snarl[to.node], Step::Link(_) | Step::History(_))
            && self.snarl.in_pin(to).remotes.len() == 1
        {
            start = to.node;
            from.node = start;
            if let Some(b) = self.snarl.get_node_info(start) {
                at = b.pos;
            }
        }
        let width = step_width(&step);
        for id in self.after(start) {
            if let Some(b) = self.snarl.get_node_info_mut(id) {
                b.pos.x += width;
            }
        }
        let right = step_width(&self.snarl[start]).max(240.0);
        let node = self.snarl.insert_node(at + egui::vec2(right, 0.0), step);
        for to in self.snarl.out_pin(from).remotes {
            self.snarl.disconnect(from, to);
            self.snarl.connect(OutPinId { node, output: 0 }, to);
        }
        self.snarl.connect(from, InPinId { node, input: 0 });
        self.untidy = true;
        node
    }

    /// What each tool for it looks for inside files.
    pub fn searches(&self) -> Vec<Search> {
        let searches = self.used().filter_map(|step| match step {
            Step::Search(search) => Some(search.clone()),
            _ => None,
        });
        searches.collect()
    }

    /// What this tool looks for inside files, if that's what it does.
    pub fn search_in(&self, node: NodeId) -> Option<&Search> {
        match self.snarl.get_node(node)? {
            Step::Search(search) => Some(search),
            _ => None,
        }
    }

    /// The nodes that come out of a tool that looks inside files.
    pub fn passed(&self, node: NodeId) -> Option<&Vec<bool>> {
        self.passed.get(&node)
    }

    /// Have a tool to look inside files, ready to type in.
    pub fn start_search(&mut self) {
        let mut steps = self.snarl.nodes_ids_data();
        let is_search = |step: &Step| matches!(step, Step::Search(_));
        let there = steps.find(|(_, b)| is_search(&b.value)).map(|(id, _)| id);
        if let Some(there) = there.filter(|_| self.searches().is_empty()) {
            self.off.remove(&there);
        }
        let node = there.unwrap_or_else(|| self.add(Step::Search(Search::default())));
        self.reveal = Some((node, Instant::now()));
        (self.focus_search, self.untidy) = (true, true);
    }

    /// How every tool for that says nodes look.
    pub fn appearances(&mut self) -> impl Iterator<Item = &mut Appearance> {
        self.snarl.nodes_mut().filter_map(|step| match step {
            Step::Appearance(look) => Some(look),
            _ => None,
        })
    }

    /// Whether there's a tool that does exactly this.
    pub fn has_step(&self, step: &Step) -> bool {
        has(&self.snarl, step)
    }

    /// What the tools do that are on.
    fn used(&self) -> impl Iterator<Item = &Step> {
        let tools = self.snarl.nodes_ids_data();
        let used = tools.filter(|(id, _)| !self.off.contains(id));
        used.map(|(_, b)| &b.value)
    }

    /// Whether there's a tool that does exactly this, and is on.
    pub fn uses(&self, step: &Step) -> bool {
        self.used().any(|s| s == step)
    }

    /// Whether there's a tool that would do exactly this, but is switched off.
    pub fn is_off(&self, step: &Step) -> bool {
        self.has_step(step) && !self.uses(step)
    }

    /// Whether nothing shows because the first or the last tool is off.
    pub fn is_end_off(&self) -> bool {
        let is_end = |step: &Step| matches!(step, Step::Data | Step::Show(_));
        self.off.iter().any(|&id| is_end(&self.snarl[id]))
    }

    /// Switch on a tool that does exactly this, if there's one that's off.
    pub fn turn_on(&mut self, step: &Step) -> bool {
        if !self.is_off(step) {
            return false;
        }
        let mut tools = self.snarl.nodes_ids_data();
        let found = tools.find(|(_, b)| b.value == *step).map(|(id, _)| id);
        found.is_some_and(|id| self.off.remove(&id))
    }

    /// Have a tool for an analysis, and have it on.
    pub fn add_analysis(&mut self, analysis: Analysis) {
        if !self.turn_on(&Step::Analyze(analysis)) && !self.has_analysis(analysis) {
            self.add(Step::Analyze(analysis));
        }
    }

    pub fn has_analysis(&self, analysis: Analysis) -> bool {
        has(&self.snarl, &Step::Analyze(analysis))
    }

    /// Every tool that leads to an analysis's tool, directly or through others.
    fn before_analysis(&self, analysis: Analysis) -> HashSet<NodeId> {
        let step = Step::Analyze(analysis);
        let tools = self.snarl.nodes_ids_data();
        let at = tools.filter(|(_, b)| b.value == step).map(|(id, _)| id);
        let mut open: Vec<NodeId> = at.collect();
        let mut found = HashSet::new();
        while let Some(node) = open.pop() {
            for input in 0..self.snarl[node].inputs() {
                let wires = self.snarl.in_pin(InPinId { node, input }).remotes;
                let from = wires.iter().map(|from| from.node);
                open.extend(from.filter(|&from| found.insert(from)));
            }
        }
        found
    }

    /// Whether an analysis can run by itself whenever what it works on changes. Not if that
    /// may depend on what it finds, or it could go on forever. `groups` is the column
    /// that odd ones are compared by, and `maker` says which analysis a column is from.
    pub fn settles(
        &self,
        analysis: Analysis,
        groups: Option<&str>,
        maker: impl Fn(&str) -> Option<Analysis>,
    ) -> bool {
        let mut before = self.before_analysis(analysis);
        before.retain(|id| !self.off.contains(id));
        let tests = before.iter().filter_map(|&node| match &self.snarl[node] {
            Step::Where(test) => Some(test.tests()),
            _ => None,
        });
        let tested = tests.flatten().filter_map(|test| match &test.field {
            Field::Column(name) => Some(name.as_str()),
            _ => None,
        });
        let groups = groups.filter(|_| analysis == Analysis::Odd);
        let mut makers = tested.chain(groups).filter_map(maker);
        // Results of analyses that come first are known before this one runs.
        makers.all(|from| {
            let step = Step::Analyze(from);
            from != analysis && (!self.uses(&step) || before.iter().any(|&b| self.snarl[b] == step))
        })
    }

    /// Every column that tools turn into something else, and into what.
    pub fn conversions(&self) -> Vec<(Convert, String)> {
        let tables = self.used().filter_map(|step| match step {
            Step::Table(all) => Some(all),
            _ => None,
        });
        let all = tables
            .flatten()
            .filter_map(|c| Some((c.to?, c.column.clone())));
        let mut all: Vec<_> = all.collect();
        // Two tools can do the same.
        all.sort();
        all.dedup();
        all
    }

    /// Make room for all that a tool can show, if what comes after is too near.
    pub fn make_room(&mut self, step: &Step) {
        let mut tools = self.snarl.nodes_ids_data();
        let found = tools.find(|(_, b)| b.value == *step);
        let Some((found, left)) = found.map(|(id, b)| (id, b.pos.x)) else {
            return;
        };
        let after = self.after(found);
        let places = after.iter().filter_map(|&id| self.snarl.get_node_info(id));
        let next = places.map(|b| b.pos.x).reduce(f32::min);
        let missing = next.map_or(0.0, |x| left + step_width(step) - x);
        if missing <= 0.0 {
            return;
        }
        for id in after {
            if let Some(b) = self.snarl.get_node_info_mut(id) {
                b.pos.x += missing;
            }
        }
        self.untidy = true;
    }

    /// Count the tools as they are now as nothing to undo.
    pub fn settle(&mut self) {
        self.last = self.filter().0;
    }

    /// Have a tool to go through time, and bring it into view.
    pub fn add_timeline(&mut self) {
        let mut steps = self.snarl.nodes_ids_data();
        let there = steps.find(|(_, b)| b.value == Step::Timeline);
        let there = there.map(|(id, _)| id);
        let node = there.unwrap_or_else(|| self.add(Step::Timeline));
        self.reveal = Some((node, Instant::now()));
        self.untidy = true;
    }

    /// Have a tool that says how nodes are arranged, since something is about to change that.
    pub fn have_layout(&mut self) {
        if !self.turn_on(&Step::Layout) && !has(&self.snarl, &Step::Layout) {
            self.add_first(Step::Layout);
        }
    }

    /// All tools that a tool leads to, directly or through others.
    fn after(&self, node: NodeId) -> HashSet<NodeId> {
        let mut found = HashSet::new();
        let mut open = vec![node];
        while let Some(node) = open.pop() {
            let next = self.snarl.out_pin(OutPinId { node, output: 0 }).remotes;
            let next = next.iter().map(|to| to.node);
            open.extend(next.filter(|&to| found.insert(to)));
        }
        found
    }

    /// Take out a tool. If it's in the middle of a row, those beside it get joined.
    fn take_out(&mut self, node: NodeId) {
        let Some(taken) = self.snarl.get_node_info(node) else {
            return;
        };
        let (step, left) = (&taken.value, taken.pos.x);
        let width = step_width(step);
        if step.inputs() == 1 && step.has_output() {
            let before = self.snarl.in_pin(InPinId { node, input: 0 }).remotes;
            let after = self.snarl.out_pin(OutPinId { node, output: 0 }).remotes;
            if !before.is_empty() {
                for &to in &after {
                    // A tool that keeps everything would drown out the others there.
                    let has_others = self.snarl.in_pin(to).remotes.len() > 1;
                    let joins = |f: &&OutPinId| !(has_others && is_everything(&self.snarl, **f));
                    let from: Vec<OutPinId> = before.iter().filter(joins).copied().collect();
                    for from in from {
                        self.snarl.connect(from, to);
                    }
                }
                // What comes after moves up, to close the gap.
                let next = after.iter().map(|to| self.snarl.get_node_info(to.node));
                let next = next.flatten().map(|b| b.pos.x).reduce(f32::min);
                let gap = next.map_or(0.0, |x| (x - left).clamp(0.0, width));
                for id in self.after(node) {
                    if let Some(b) = self.snarl.get_node_info_mut(id) {
                        b.pos.x -= gap;
                    }
                }
                self.untidy = true;
            }
        }
        self.snarl.remove_node(node);
        // Its number may go to another tool.
        self.colors.remove(&node);
        self.narrow.remove(&node);
        self.off.remove(&node);
        self.sizes.remove(&node);
        self.rects.remove(&node);
    }

    /// Add a tool. One that passes nodes on goes right before the end, if it's clear
    /// where that is; others go in the middle of what's in view.
    fn add(&mut self, step: Step) -> NodeId {
        let ends = self.snarl.nodes_ids_data();
        let mut ends = ends.filter(|(_, b)| matches!(b.value, Step::Show(_)));
        let end = match (ends.next(), ends.next()) {
            (Some((id, _)), None) => Some(id),
            _ => None,
        };
        match end {
            Some(end) if step.inputs() == 1 && step.has_output() => self.insert_before(end, step),
            _ => {
                let middle = self.to_screen.inverse() * self.canvas.center();
                self.snarl.insert_node(middle, step)
            }
        }
    }
}

/// The tools as egui-snarl draws them.
fn to_snarl(filter: &Filter) -> Snarl<Step> {
    let mut snarl = Snarl::new();
    let insert = |b: &Placed| snarl.insert_node(b.at.into(), b.step.clone());
    let ids: Vec<NodeId> = filter.tools.iter().map(insert).collect();
    for wire in &filter.wires {
        let from = OutPinId {
            node: ids[wire.from],
            output: 0,
        };
        let to = InPinId {
            node: ids[wire.to],
            input: wire.input,
        };
        snarl.connect(from, to);
    }
    snarl
}

/// The tools for which something `is_so`, once they're in `snarl`.
fn those_in(
    snarl: &Snarl<Step>,
    filter: &Filter,
    is_so: impl Fn(&Placed) -> bool,
) -> HashSet<NodeId> {
    let ids = snarl.nodes_ids_data().map(|(id, _)| id);
    let all = ids.zip(&filter.tools);
    all.filter(|(_, b)| is_so(b)).map(|(id, _)| id).collect()
}

/// The colors that tools have, once they're in `snarl`.
fn colors_in(snarl: &Snarl<Step>, filter: &Filter) -> HashMap<NodeId, [u8; 3]> {
    let ids = snarl.node_ids().map(|(id, _)| id);
    let all = ids.zip(&filter.tools);
    all.filter_map(|(id, b)| Some((id, b.color?))).collect()
}

/// The tools as the analysis knows them, and which each one is on screen.
fn to_filter(snarl: &Snarl<Step>) -> (Filter, Vec<NodeId>) {
    let (mut tools, mut ids) = (Vec::new(), Vec::new());
    for (id, node) in snarl.nodes_ids_data() {
        tools.push(Placed::new(node.pos.into(), node.value.clone()));
        ids.push(id);
    }
    let number: HashMap<NodeId, usize> = ids.iter().enumerate().map(|(i, id)| (*id, i)).collect();
    let mut wires: Vec<Wire> = snarl
        .wires()
        .map(|(from, to)| Wire {
            from: number[&from.node],
            to: number[&to.node],
            input: to.input,
        })
        .collect();
    // They come in any order, which would look like a change.
    wires.sort_by_key(|w| (w.to, w.input, w.from));
    (Filter { tools, wires }, ids)
}

impl App {
    /// Work out the tools again if anything they depend on changed.
    pub(super) fn update_tools(&mut self) {
        // While a graph is being opened, they change by themselves.
        let looks = self.looks().filter(|_| self.graph_opening.is_none());
        let (all_selected, all_pinned) = (self.selected_nodes(), self.pinned_nodes());
        let (Some(d), Some(table)) = (&mut self.dataset, &mut self.table) else {
            return;
        };
        let (filter, ids) = self.tools.filter();
        self.tools.remember(&filter, looks);
        let filter = filter.in_use();
        // Working it all out again takes a moment, so only for what makes a difference.
        let uses = |field: Field| {
            filter.tools.iter().any(|b| match &b.step {
                Step::Where(test) => test.tests().any(|t| t.field == field),
                Step::Near(_) => field == Field::Selected,
                _ => false,
            })
        };
        let basis = Basis {
            pinned: if uses(Field::Pinned) {
                all_pinned
            } else {
                Vec::new()
            },
            selected: if uses(Field::Selected) {
                all_selected
            } else {
                Vec::new()
            },
            network: d.network.clone(),
            absent: d.not_drawn(),
            directed: d.directed_links(),
            reversed: d
                .layering
                .as_ref()
                .map_or(self.links_reversed, |l| l.reversed),
            answers: self.searching.answers(),
            filter,
        };
        // Going back to everything just before there's an answer would flicker.
        let is_like_before =
            |b: &Basis| Arc::ptr_eq(&b.network, &basis.network) && b.absent == basis.absent;
        if self.tools.from.as_ref().is_some_and(is_like_before) && self.searching.is_nearly_there()
        {
            return;
        }
        if self.tools.from.as_ref().is_some_and(|b| b.is_same(&basis)) {
            return;
        }
        // Which links there are can't change from version to version by what's shown then, so
        // this goes by all of them at once.
        let whole = d.network_for_places();
        let makings = basis.filter.makings(
            &World {
                network: &whole,
                absent: &vec![false; whole.names.len()],
                selected: &basis.selected,
                pinned: &basis.pinned,
                directed: 0,
                reversed: false,
                answers: &basis.answers,
            },
            |column| d.maker(column).is_some(),
        );
        let mut problems = HashMap::new();
        let mut wanted = Vec::new();
        for (i, making) in makings {
            match making {
                Ok(making) if !wanted.contains(&making) => wanted.push(making),
                Ok(_) => {}
                Err(why) => {
                    problems.insert(ids[i], why);
                }
            }
        }
        self.linking.wanted = Some(wanted);
        let histories = basis.filter.histories().into_iter();
        self.linking.histories = Some(histories.map(String::from).collect());
        let outcomes = basis.filter.evaluate(&World {
            network: &basis.network,
            absent: &basis.absent,
            selected: &basis.selected,
            pinned: &basis.pinned,
            directed: basis.directed,
            reversed: basis.reversed,
            answers: &basis.answers,
        });
        // All that are there counts as everything, whatever let them through.
        let is_all = |nodes: &[bool]| nodes.iter().zip(&basis.absent).all(|(n, a)| n != a);
        let mut wired: HashMap<Analysis, Nodes> = HashMap::new();
        for (b, outcome) in basis.filter.tools.iter().zip(&outcomes) {
            if let (Step::Analyze(analysis), Ok(nodes)) = (&b.step, outcome) {
                let nodes = (!is_all(nodes)).then(|| nodes.clone());
                wired.insert(*analysis, nodes);
            }
        }
        let tools = ids.iter().zip(&basis.filter.tools).zip(&outcomes);
        let passed = tools.filter_map(|((id, b), outcome)| match (&b.step, outcome) {
            (Step::Search(_), Ok(nodes)) => Some((*id, nodes.clone())),
            _ => None,
        });
        self.tools.passed = passed.collect();
        let looks = basis.filter.looks(&outcomes);
        let (painted, paint) = paint(d, &looks, &ids);
        let sizes = looks
            .iter()
            .map(|(_, look, nodes)| (look.size.clone(), nodes.to_vec()));
        let sizes: Vec<(SizeBy, Vec<bool>)> = sizes.collect();
        // The column they go by may be back, with what an analysis found anew.
        let is_new = |b: &Basis| !Arc::ptr_eq(&b.network, &basis.network);
        let is_resized = sizes != d.sizes
            || (self.tools.from.as_ref().is_some_and(is_new)
                && sizes.iter().any(|(by, _)| matches!(by, SizeBy::Column(_))));
        let is_restyled = paint != self.paint || is_resized;
        (self.tools.painted, self.paint) = (painted, paint);
        if is_resized {
            d.sizes = sizes;
            d.resize();
        }
        let effect = Some(basis.filter.effect(&outcomes));
        let effect = effect.filter(|e| !e.is_nothing(&basis.absent));
        let is_empty = !basis.filter.has_result();
        let effect = match is_empty {
            true => Effect {
                shown: vec![false; basis.absent.len()],
                ..Effect::default()
            },
            false => effect.unwrap_or_default(),
        };
        self.tools.is_empty = is_empty;
        let count = |nodes: Vec<bool>| nodes.iter().filter(|is_in| **is_in).count();
        let counts = outcomes.into_iter().map(|o| o.map(count));
        self.tools.outcomes = ids.into_iter().zip(counts).collect();
        for (id, why) in problems {
            self.tools.outcomes.insert(id, Err(why));
        }
        self.tools.from = Some(basis);
        if d.effect == effect {
            self.rewire(wired);
            if is_restyled {
                self.recolor();
            }
            return;
        }
        table.passes = if effect.shown.is_empty() && effect.bright.is_empty() {
            Vec::new()
        } else {
            let nodes = 0..d.network.graph.node_count();
            nodes.map(|n| effect.passes(n)).collect()
        };
        d.effect = effect;
        table.update(&d.network);
        self.rewire(wired);
        self.recolor();
    }

    /// The node graph, with buttons above it.
    pub(super) fn graph(&mut self, ui: &mut egui::Ui) {
        let busy = self.busy();
        let Some(looks) = self.looks() else { return };
        let (choices, summaries) = (self.choices(), self.summaries());
        let can_run = self.can_find();
        let before = Present::new(&self.tools);
        let mut go_back = None;
        let tools = &mut self.tools;
        self.work.bar(ui, |ui| {
            ui.menu_button("Add", |ui| {
                if let Some(step) = choose_step(ui, &tools.offers, |s| can_add(&tools.snarl, s)) {
                    match step {
                        // Tools that come after it can use what it reads.
                        Step::Table(_) | Step::Folder(_) | Step::Link(_) | Step::History(_) => {
                            let node = tools.add_first(step);
                            tools.reveal = Some((node, Instant::now()));
                        }
                        step => {
                            let node = tools.add(step);
                            tools.reveal = Some((node, Instant::now()));
                        }
                    }
                }
            });
            let undo = ui.add_enabled(!busy && !tools.undo.is_empty(), egui::Button::new("Undo"));
            let typing = ui.ctx().egui_wants_keyboard_input();
            let keys = egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, egui::Key::Z);
            if undo.clicked() || (!busy && !typing && ui.input_mut(|i| i.consume_shortcut(&keys))) {
                go_back = tools.undo();
            }
            let hint = "Zooms so that every tool is in view";
            let fit = ui.add_enabled(
                tools.snarl.nodes().next().is_some(),
                egui::Button::new("Fit All"),
            );
            if fit.on_hover_text(hint).clicked() {
                tools.fit = true;
            }
            let hint = "Puts the tools in order, to suit the room there is. They stay that way \
                        until you move one.";
            if ui.button("Tidy Up").on_hover_text(hint).clicked() {
                tools.tidy_up();
            }
            // Not worth a line of its own, where lines wrap.
            if !ui.layout().main_wrap() {
                let hint = "Drag from dot to dot to connect. Right-click for more.";
                ui.add(egui::Label::new(egui::RichText::new(hint).weak()).truncate());
            }
        });

        // Everything that an analysis found, next to the tools.
        let listed = self.analyses.listed;
        let is_there = |listed: &Listed| match *listed {
            Listed::Analysis(analysis) => self.tools.uses(&Step::Analyze(analysis)),
            Listed::Search(node) => self.tools.search_in(node).is_some(),
            Listed::HiddenPairs => self.dataset.as_ref().is_some_and(|d| d.files.is_some()),
            Listed::Problems => self.dataset.as_ref().is_some_and(|d| d.problems.count > 0),
            Listed::Differences => self
                .dataset
                .as_ref()
                .is_some_and(|d| d.compared().is_some()),
        };
        if let Some(listed) = listed.filter(is_there) {
            let (name, width) = match listed {
                Listed::Differences => ("differences", 420.0),
                Listed::HiddenPairs => ("hidden pairs", 420.0),
                Listed::Analysis(_) => ("found", 330.0),
                Listed::Problems => ("problems", 420.0),
                // Lines of code are long.
                Listed::Search(_) => ("lines", 560.0),
            };
            let room = ui.available_size();
            // Below the tools if there's more room there.
            let panel = match room.x < room.y * 1.2 {
                true => egui::Panel::bottom((name, "below")).default_size(room.y * 0.4),
                false => egui::Panel::right(name).default_size(width),
            };
            let panel = panel.resizable(true).size_range(0.0..=f32::INFINITY);
            panel.show(ui, |ui| {
                any_size(ui, |ui| match listed {
                    Listed::Analysis(analysis) => self.found_list(ui, analysis),
                    Listed::Search(node) => self.lines_found(ui, node),
                    Listed::HiddenPairs => {
                        if closing_title(ui, "Hidden pairs", "Close this list") {
                            self.analyses.listed = None;
                        }
                        self.pairs_list(ui);
                    }
                    Listed::Problems => {
                        if closing_title(ui, "To check", "Close this list") {
                            self.analyses.listed = None;
                        }
                        self.problems_list(ui);
                    }
                    Listed::Differences => {
                        if closing_title(ui, "What's different", "Close this list") {
                            self.analyses.listed = None;
                        }
                        scroll_both_ways(ui, |ui| self.compare_section(ui));
                    }
                })
            });
        }

        let legends = self.legends();
        let folders = self.folder_tool();
        // What was clicked in there may have changed the tools.
        let (Some(d), tools) = (&self.dataset, &mut self.tools) else {
            return;
        };
        let moment = window(self.timeline.as_ref());
        let were_open = self.legends_open.clone();
        let canvas = ui.available_rect_before_wrap();
        // In order, they follow an edge that's dragged, or a list that opens next to them.
        let change = canvas.size() - tools.fitted_to;
        tools.untidy |= !tools.by_hand && change.abs().max_elem() > RESIZED;
        let is_moved = (canvas.size() - tools.canvas.size()).abs().max_elem() > DOCKED;
        if is_moved && !tools.by_hand {
            // They go in other rows, so begin where those do.
            let first = tools.snarl.nodes_ids_data();
            let mut first = first.filter(|(_, b)| b.value == Step::Data);
            tools.reveal = first.next().map(|(id, _)| (id, Instant::now()));
        }
        // Tools go along with the panel, or they'd stay behind when it moves.
        let mut shift = canvas.min - tools.canvas.min;
        tools.canvas = canvas;
        let is_untidy = std::mem::take(&mut tools.untidy);
        let fits = std::mem::take(&mut tools.fit) || (is_untidy && tools.following);
        if fits || is_untidy {
            tools.put_in_order();
        } else {
            shift += tools.way_to_new();
        }
        // Scrolling over a list moves that, not all of the tools.
        let is_over_list = |list: &egui::Rect| ui.rect_contains_pointer(*list);
        let mut scrolled = egui::Vec2::ZERO;
        if std::mem::take(&mut tools.lists).iter().any(is_over_list) {
            ui.input_mut(|i| scrolled = std::mem::take(&mut i.smooth_scroll_delta));
        }
        // A menu may open here, and new tools go to this place and not to the menu's. Clicks
        // in the menu itself aren't over the canvas.
        let clicked = ui.input(|i| {
            let p = &i.pointer;
            let is_click = p.secondary_pressed() || p.any_released();
            p.interact_pos().filter(|_| is_click)
        });
        if let Some(clicked) = clicked.filter(|_| ui.rect_contains_pointer(tools.canvas)) {
            tools.menu_at = tools.to_screen.inverse() * clicked;
        }
        let places = tools.snarl.nodes_ids_data();
        let places: HashMap<NodeId, egui::Pos2> = places.map(|(id, b)| (id, b.pos)).collect();
        // The library wants the pointer within two pixels of a wire, which is hard to do.
        let ctx = ui.ctx().clone();
        let pin = |pin| ctx.data(|data| data.get_temp(pin_place(pin)));
        let hovered = ui.input(|i| i.pointer.hover_pos());
        let near = hovered
            .filter(|_| ui.rect_contains_pointer(tools.canvas))
            .and_then(|p| {
                let reach = REACH / tools.to_screen.scaling;
                tools.wire_near(tools.to_screen.inverse() * p, reach, pin)
            });
        if ui.input(|i| i.pointer.secondary_pressed()) {
            tools.wire_pressed = near;
        }
        let mut viewer = Viewer {
            is_on_wire: tools.wire_pressed.is_some(),
            network: &d.network,
            summaries: &d.summaries,
            controls: Controls {
                dataset: d,
                linking: self.linking.is_busy(),
                refused: self.history_refused,
                looks: looks.clone(),
                resting: std::mem::take(&mut self.resting),
                folders,
                scrolled,
                lists: Vec::new(),
                wish: None,
                legends,
                legends_open: std::mem::take(&mut self.legends_open),
                timeline: self.timeline.take(),
                choices: choices.clone(),
                summaries,
                searching: &self.searching,
                focus_search: std::mem::take(&mut tools.focus_search),
                can_run,
                busy,
            },
            outcomes: &tools.outcomes,
            passed: &tools.passed,
            colors: &mut tools.colors,
            narrow: &mut tools.narrow,
            off: &mut tools.off,
            to_screen: &mut tools.to_screen,
            shift,
            fit: fits.then(|| fitting(tools.canvas, &tools.snarl, &tools.fitted)),
            sizes: &mut tools.sizes,
            rects: &mut tools.rects,
            hidden: Vec::new(),
            has_grown: false,
            was_placed: false,
            menu_at: tools.menu_at,
            offers: &tools.offers,
            wire_clicked: None,
            change: None,
            removed: Vec::new(),
        };
        let is_dragging = ui.data_mut(|data| data.remove_temp::<bool>(wire_dragged()));
        if is_dragging != Some(true) {
            viewer.hidden = viewer.hidden_wires(&tools.snarl, pin);
        }
        // Wires go behind tools, except while one is being dragged. It would be hard to see
        // where that goes.
        let wire_layer = match is_dragging {
            Some(true) => WireLayer::AboveNodes,
            _ => WireLayer::BehindNodes,
        };
        let style = SnarlStyle {
            wire_layer: Some(wire_layer),
            collapsible: Some(false),
            // A double-click would zoom.
            centering: Some(false),
            max_scale: Some(1.0),
            min_scale: Some(SMALLEST),
            pin_size: Some(15.0),
            bg_pattern: Some(BackgroundPattern::grid(egui::Vec2::splat(GRID_LINES), 0.0)),
            bg_pattern_stroke: Some(egui::Stroke::new(1.0, egui::Color32::from_gray(20))),
            ..SnarlStyle::new()
        };
        let id = egui::Id::unique("node graph");
        let canvas = SnarlWidget::new().id(id).style(style);
        // Text that can be selected would keep right-clicks from the tool it's in.
        ui.scope(|ui| {
            ui.style_mut().interaction.selectable_labels = false;
            canvas.show(&mut tools.snarl, &mut viewer, ui);
        });
        let has_grown = viewer.has_grown;
        let was_placed = viewer.was_placed;
        let (mut removed, change) = (viewer.removed, viewer.change);
        let is_click = ui.input(|i| i.pointer.secondary_clicked());
        let wire_clicked = near
            .filter(|wire| is_click && tools.wire_pressed == Some(*wire))
            .or(viewer.wire_clicked);
        let (chosen, wish) = (viewer.controls.looks, viewer.controls.wish);
        let new_choices = viewer.controls.choices;
        self.timeline = viewer.controls.timeline;
        self.resting = viewer.controls.resting;
        self.legends_open = viewer.controls.legends_open;
        let lists = viewer.controls.lists.into_iter();
        tools.lists = lists.map(|list| tools.to_screen * list).collect();

        tools.keep_on_grid(&places, ui.input(|i| i.pointer.any_down()), pin);
        // The one to drop a tool on, whose menu is open, or that a right-click would be for.
        let is_free = !ui.input(|i| i.pointer.any_down()) && !egui::Popup::is_any_open(&ctx);
        let with_menu = tools.wire_clicked.map(|(from, to, _)| (from, to));
        let marked = tools.over_wire.or(with_menu);
        if let Some((from, to)) = marked.or(near.filter(|_| is_free))
            && let (Some(a), Some(b)) = (pin(AnyPin::Out(from)), pin(AnyPin::In(to)))
        {
            let points = curve(a, b).into_iter().map(|p| tools.to_screen * p);
            mark_wire(ui, tools.canvas, points.collect());
        }
        // Someone chose where it goes.
        tools.by_hand |= was_placed;
        // Until tools were drawn once, how large they are is a guess.
        let outgrown = tools.sizes.iter().any(|(id, size)| {
            let room = tools.fitted.get(id);
            // Made narrow to save room, so the others move closer.
            let gives_room =
                |room: &egui::Vec2| tools.narrow.contains(id) && room.x - size.x > SLACK;
            room.is_none_or(|room| (*size - *room).max_elem() > SLACK || gives_room(room))
        });
        tools.fit |= outgrown && fits;
        tools.untidy |= outgrown || has_grown || self.legends_open != were_open;
        if tools.fit || tools.untidy || tools.reveal.is_some() {
            ui.ctx().request_repaint();
        }

        let is_over = ui.rect_contains_pointer(tools.canvas);
        if is_over && !ui.ctx().egui_wants_keyboard_input() {
            let keys = [egui::Key::Delete, egui::Key::Backspace];
            if ui.input(|i| keys.iter().any(|k| i.key_pressed(*k))) {
                removed.extend(egui_snarl::ui::get_selected_nodes(id, ui.ctx()));
            }
        }
        for node in removed {
            tools.take_out(node);
        }
        if let Some(change) = change {
            tools.change(change);
        }
        tools.wire_menu(ui);
        // From the next frame on, or this same click would close it again.
        if let Some((from, to)) = wire_clicked
            && let Some(at) = ui.input(|i| i.pointer.interact_pos())
        {
            tools.wire_clicked = Some((from, to, at));
            ui.ctx().request_repaint();
        }
        if window(self.timeline.as_ref()) != moment {
            self.recolor();
        }
        let ctx = ui.ctx().clone();
        let is_undo = go_back.is_some();
        self.follow_switches(&before, &looks, is_undo);
        if let Some(before) = go_back {
            self.follow_undo();
            self.graph_opening = None;
            self.message = None;
            // They may be about numbers from a tool that's back.
            self.update_values(&ctx);
            self.apply_looks(&ctx, &before, true);
        } else if chosen != looks {
            self.forget_resting(&chosen, &looks);
            self.apply_looks(&ctx, &chosen, false);
        }
        if !is_undo {
            self.follow_removals(&ctx, &before);
        }
        // Those in the list may have changed too, so only if these did.
        if new_choices != choices {
            self.apply_choices(new_choices);
        }
        if let Some(wish) = wish {
            self.grant(&ctx, wish);
        }
    }

    /// Say that the node graph leaves some nodes out, or that a tool in it has a problem.
    pub(super) fn graph_status(&mut self, ui: &mut egui::Ui) {
        let Some(d) = &self.dataset else { return };
        // A tool that can't work would otherwise go unnoticed while the table shows.
        let has_problem = self.tools.outcomes.values().any(Result::is_err);
        if has_problem && self.work.tab != Tab::Graph {
            ui.weak("·");
            let warning =
                egui::RichText::new("A tool can't work").color(ui.visuals().warn_fg_color);
            if ui
                .small_button(warning)
                .on_hover_text("Show the node graph")
                .clicked()
            {
                self.show_tab(Tab::Graph);
                return;
            }
        }
        if d.effect == Effect::default() {
            return;
        }
        // Of the same nodes as the number before it: those in this version.
        let passed = (0..d.network.graph.node_count())
            .filter(|&n| !d.absent[n as usize] && d.effect.passes(n))
            .count();
        let passed = with_commas(passed as u64);
        ui.weak(format!("· {passed} pass the node graph"));
    }
}

/// The colors that tools give, and which tools those are. Later ones of `looks` go over
/// earlier ones.
fn paint(
    d: &Dataset,
    looks: &[(usize, Appearance, &[bool])],
    ids: &[NodeId],
) -> (Vec<NodeId>, Paint) {
    let mut painted = Vec::new();
    let mut layers = Vec::new();
    for (i, look, nodes) in looks {
        if let Some(coloring) = d.coloring_by(look) {
            painted.push(ids[*i]);
            layers.push((coloring, *nodes));
        }
    }
    (painted, Paint::new(d.network.names.len(), layers))
}

/// About how much room a tool takes.
fn room_for(step: &Step) -> egui::Vec2 {
    match step {
        Step::Layout | Step::Search(_) | Step::Appearance(_) => TALL_TOOL,
        Step::Link(Linker::PointsTo(_) | Linker::Same(_)) => TALL_TOOL,
        Step::Analyze(_) => ANALYSIS_TOOL,
        Step::Folder(_) => FOLDER_TOOL,
        Step::Data => DATA_TOOL,
        Step::Table(all) => {
            let more = all.len().saturating_sub(1) as f32;
            TABLE_TOOL + egui::vec2(0.0, COLUMN_ROOM * more)
        }
        Step::Timeline => WIDE_TOOL,
        Step::Where(test) => FILTER_TOOL + egui::vec2(0.0, MORE_ROOM * test.more.len() as f32),
        _ => TOOL,
    }
}

/// The color of the dots that wires go to, and of most wires.
const DOT: egui::Color32 = egui::Color32::from_gray(170);

/// How much of a wire's color is left where it's behind a tool.
const HIDDEN: f32 = 0.45;

/// How close to a wire a tool has to be let go to become part of it.
const CLOSE: f32 = 12.0;

/// How close to a wire the pointer has to be, on screen.
const REACH: f32 = 12.0;

/// How far after this tool the next one goes.
fn step_width(step: &Step) -> f32 {
    room_for(step).x + APART - TOOL.x
}

/// Whether there's a tool that does this already.
fn has(snarl: &Snarl<Step>, step: &Step) -> bool {
    snarl.nodes().any(|s| s == step)
}

/// Whether another tool like this makes sense. Some settings are the same for every node, and
/// what an analysis found is kept once, so one tool is enough for those.
fn can_add(snarl: &Snarl<Step>, step: &Step) -> bool {
    match step {
        Step::Data => !has(snarl, step),
        // Each can do something else, once that's chosen.
        Step::Where(_) | Step::Table(_) | Step::Appearance(_) => true,
        step => !step.is_passing() || !has(snarl, step),
    }
}

/// Choose a tool to put between others, from a menu inside a menu.
fn choose_injected(ui: &mut egui::Ui, snarl: &Snarl<Step>, offers: &[Step]) -> Option<Step> {
    let fits = |s: &Step| s.inputs() > 0 && s.has_output() && can_add(snarl, s);
    let menu = ui.menu_button("Inject", |ui| choose_step(ui, offers, fits));
    menu.inner.flatten()
}

/// Puts all tools in the middle of the canvas, smaller if they need it.
fn fitting(
    canvas: egui::Rect,
    snarl: &Snarl<Step>,
    sizes: &HashMap<NodeId, egui::Vec2>,
) -> TSTransform {
    let tools = snarl.nodes_ids_data().map(|(id, b)| {
        let size = sizes.get(&id).copied();
        egui::Rect::from_min_size(b.pos, size.unwrap_or_else(|| room_for(&b.value)))
    });
    let Some(all) = tools.reduce(|a, b| a.union(b)) else {
        return TSTransform::from_translation(canvas.center().to_vec2());
    };
    let room = canvas.size() / (all.size() + egui::vec2(40.0, 24.0));
    let scale = room.min_elem().clamp(SMALLEST, 1.0);
    let shift = canvas.center().to_vec2() - scale * all.center().to_vec2();
    TSTransform::new(shift, scale)
}

/// How far to move something to have it in view, or at least its top left corner.
fn into_view(rect: egui::Rect, canvas: egui::Rect) -> egui::Vec2 {
    let canvas = canvas.shrink(12.0);
    let along = |low: f32, high: f32, from: f32, to: f32| {
        let back = (to - high).min(0.0);
        back + (from - (low + back)).max(0.0)
    };
    egui::vec2(
        along(rect.left(), rect.right(), canvas.left(), canvas.right()),
        along(rect.top(), rect.bottom(), canvas.top(), canvas.bottom()),
    )
}

/// A menu of tools to add. `offers` are those that only make sense for what's open.
fn choose_step(ui: &mut egui::Ui, offers: &[Step], fits: impl Fn(&Step) -> bool) -> Option<Step> {
    let grow = Grow {
        along: Follow::Links,
        steps: 1,
        keep: true,
    };
    let steps = [
        (
            Step::Where(Where::default()),
            "Keep only nodes with a certain detail",
        ),
        (
            Step::Folder(String::new()),
            "Choose a folder, to keep only the files in it",
        ),
        (
            Step::Search(Search::default()),
            "Keep only files with some text in them",
        ),
        (
            Step::Near(grow),
            "Keep only what's linked to the selected nodes or folder",
        ),
        (Step::Grow(grow), "Add nodes that are linked"),
        (Step::Combine(Combine::Both), "Make one set of two"),
        (Step::Invert, "Everything that didn't come in"),
        (
            Step::Table(vec![Conversion::default()]),
            "Turn a column into something else: text into x and y, a color or a time",
        ),
        (Step::Data, "Everything that's open"),
        (
            Step::Show(Show::Color([255, 215, 74])),
            "Fade, hide or color",
        ),
        (
            Step::Appearance(Appearance::default()),
            "Give the nodes that come in a color and a size",
        ),
        (
            Step::Layout,
            "What decides where nodes go: links, folders, or details for x, y and z",
        ),
        (
            Step::Timeline,
            "Play through a detail, such as a date, or through versions",
        ),
    ];
    let analyses = Analysis::ALL.map(|a| (Step::Analyze(a), analyses::hint(a)));
    let linkers = linkers::all().map(|(linker, hint)| (Step::Link(linker), hint));
    let steps = steps.into_iter().chain(analyses).chain(linkers);
    let steps = steps.map(|(step, hint)| (step, hint.to_string()));
    let offers = offers.iter().map(|step| {
        let hint = match step {
            Step::History(system) => {
                format!("Go by what {system} knows: who changed the files, and when")
            }
            step => format!("Link each {} file to those it uses", title(step)),
        };
        (step.clone(), hint)
    });
    let mut steps: Vec<_> = steps.chain(offers).filter(|(s, _)| fits(s)).collect();
    steps.sort_by_key(|(step, _)| (section(step), title(step)));
    let mut chosen = None;
    // Side by side, since there isn't always room for all of them in one column.
    ui.horizontal_top(|ui| {
        for column in Section::COLUMNS {
            let steps = steps.iter().filter(|(s, _)| column.contains(&section(s)));
            let steps: Vec<_> = steps.collect();
            if steps.is_empty() {
                continue;
            }
            ui.vertical(|ui| {
                let mut last = None;
                for (step, hint) in steps {
                    let section = section(step);
                    if last != Some(section) {
                        if last.is_some() {
                            ui.add_space(8.0);
                        }
                        ui.weak(section.title());
                        last = Some(section);
                    }
                    if ui.button(title(step)).on_hover_text(hint).clicked() {
                        chosen = Some(step.clone());
                        ui.close();
                    }
                }
            });
        }
    });
    chosen
}

/// The parts of the menu, in the order that tools usually come in a graph.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Section {
    Data,
    Nodes,
    Links,
    Patterns,
    Display,
}

impl Section {
    /// Which are above each other, from left to right.
    const COLUMNS: [&'static [Self]; 3] = [
        &[Self::Data, Self::Nodes],
        &[Self::Links],
        &[Self::Patterns, Self::Display],
    ];

    fn title(self) -> &'static str {
        match self {
            Section::Data => "Data",
            Section::Nodes => "Choose nodes",
            Section::Links => "Make links",
            Section::Patterns => "Find patterns",
            Section::Display => "Display",
        }
    }
}

/// Where in the menu a kind of tool is.
fn section(step: &Step) -> Section {
    match step {
        Step::Data | Step::Table(_) | Step::History(_) => Section::Data,
        Step::Where(_)
        | Step::Folder(_)
        | Step::Search(_)
        | Step::These(_)
        | Step::Near(_)
        | Step::Grow(_)
        | Step::Combine(_)
        | Step::Invert => Section::Nodes,
        Step::Link(_) => Section::Links,
        Step::Analyze(_) => Section::Patterns,
        Step::Appearance(_) | Step::Layout | Step::Timeline | Step::Show(_) => Section::Display,
    }
}

/// What a kind of tool is called.
fn title(step: &Step) -> &'static str {
    match step {
        Step::Data => "Data",
        Step::Where(_) => "Filter",
        Step::Folder(_) => "Folder",
        Step::Search(_) => "Search in Files",
        Step::These(_) => "Only These",
        Step::Near(_) => "Near Selection",
        Step::Grow(_) => "Add Linked Nodes",
        Step::Combine(_) => "Combine",
        Step::Invert => "Invert",
        Step::Table(_) => "Table",
        Step::Appearance(_) => "Appearance",
        Step::Layout => "Layout",
        Step::Timeline => "Timeline",
        Step::Analyze(analysis) => analyses::title(*analysis),
        Step::Link(linker) => linkers::title(linker),
        Step::History(system) => histories::title(system),
        Step::Show(_) => "Result",
    }
}

/// Draws the tools for egui-snarl.
struct Viewer<'a> {
    network: &'a Network,
    summaries: &'a [Summary],
    controls: Controls<'a>,
    outcomes: &'a HashMap<NodeId, Result<usize, String>>,
    passed: &'a HashMap<NodeId, Vec<bool>>,
    colors: &'a mut HashMap<NodeId, [u8; 3]>,
    narrow: &'a mut HashSet<NodeId>,
    off: &'a mut HashSet<NodeId>,
    to_screen: &'a mut TSTransform,
    /// How far the panel moved.
    shift: egui::Vec2,
    /// The last right-click was on a wire, so the menu of the background stays closed.
    is_on_wire: bool,
    /// Where tools go on screen, to bring them all into view.
    fit: Option<TSTransform>,
    /// How large each tool turns out.
    sizes: &'a mut HashMap<NodeId, egui::Vec2>,
    /// Where each of them was drawn last.
    rects: &'a mut HashMap<NodeId, egui::Rect>,
    /// Dots along each wire, for where that's behind a tool.
    hidden: Vec<(egui::Rect, Vec<egui::Shape>)>,
    /// A tool was added at a place of someone's choice.
    was_placed: bool,
    /// Where that is: where the menu was opened.
    menu_at: egui::Pos2,
    /// Tools that only make sense for what's open.
    offers: &'a [Step],
    /// A wire that was right-clicked.
    wire_clicked: Option<(OutPinId, InPinId)>,
    /// Something chosen from a menu, to do afterward.
    change: Option<Change>,
    /// A tool got taller, so they may not fit anymore.
    has_grown: bool,
    /// Tools to take out afterward.
    removed: Vec<NodeId>,
}

impl SnarlViewer<Step> for Viewer<'_> {
    fn title(&mut self, step: &Step) -> String {
        title(step).into()
    }

    fn inputs(&mut self, step: &Step) -> usize {
        step.inputs()
    }

    fn outputs(&mut self, step: &Step) -> usize {
        usize::from(step.has_output())
    }

    fn show_header(
        &mut self,
        node: NodeId,
        _: &[InPin],
        _: &[OutPin],
        ui: &mut egui::Ui,
        snarl: &mut Snarl<Step>,
    ) {
        if let Some(rect) = self.rects.get(&node).copied() {
            // As much room below the title as above it.
            let (top, line) = (
                ui.cursor().top(),
                ui.text_style_height(&egui::TextStyle::Body),
            );
            let bottom = top + line + (top - rect.top());
            self.show_hidden(ui, rect.with_max_y(bottom));
        }
        let title = egui::RichText::new(title(&snarl[node])).strong();
        let title = match self.off.contains(&node) {
            true => ui.weak(title.strikethrough()),
            false => ui.label(title),
        };
        let height = title.rect.height();
        // The buttons go to the right. Only the room they need counts, or a tool that got wide
        // once would stay like that.
        let id = egui::Id::unique(("buttons of a tool", node));
        let width = ui.data(|data| data.get_temp(id)).unwrap_or(60.0);
        ui.add_space(6.0);
        let (mut room, _) = ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::hover());
        room.max.x = room.max.x.max(ui.max_rect().right());
        let layout = egui::Layout::right_to_left(egui::Align::Center);
        let mut buttons = ui.new_child(egui::UiBuilder::new().max_rect(room).layout(layout));
        self.show_buttons(node, &mut buttons, snarl);
        let needed = buttons.min_rect().width();
        if needed != width {
            ui.data_mut(|data| data.insert_temp(id, needed));
            ui.ctx().request_repaint();
        }
    }

    // Rust: `impl SnarlPin` says what it can do, not which type it is.
    #[allow(refining_impl_trait)]
    fn show_input(
        &mut self,
        pin: &InPin,
        ui: &mut egui::Ui,
        snarl: &mut Snarl<Step>,
    ) -> impl SnarlPin + 'static {
        if pin.id.input == 0 {
            self.show_hidden_behind(ui, pin.id.node);
        }
        if let Step::Combine(_) = snarl[pin.id.node] {
            ui.weak(["first", "second"][pin.id.input]);
        }
        dot().of(AnyPin::In(pin.id))
    }

    #[allow(refining_impl_trait)]
    fn show_output(
        &mut self,
        pin: &OutPin,
        ui: &mut egui::Ui,
        snarl: &mut Snarl<Step>,
    ) -> impl SnarlPin + 'static {
        if snarl[pin.id.node].inputs() == 0 {
            self.show_hidden_behind(ui, pin.id.node);
        }
        if let Some(Ok(count)) = self.outcomes.get(&pin.id.node) {
            self.show_count(ui, *count);
        }
        let dot = dot_in(self.dot_color(pin.id.node, snarl));
        dot.of(AnyPin::Out(pin.id))
    }

    fn has_body(&mut self, step: &Step) -> bool {
        !matches!(step, Step::Invert)
    }

    fn show_body(
        &mut self,
        node: NodeId,
        _: &[InPin],
        _: &[OutPin],
        ui: &mut egui::Ui,
        snarl: &mut Snarl<Step>,
    ) {
        ui.vertical(|ui| {
            // Tools grow with what's in them, so nothing has to go on a second line.
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
            let is_off = self.off.contains(&node);
            if is_off {
                // Nothing in there would have any effect.
                ui.disable();
            }
            match &mut snarl[node] {
                Step::Data => self.controls.source(ui),
                Step::Where(test) => self.show_tests(ui, test),
                Step::Appearance(look) => self.controls.appearance(ui, node, look),
                Step::Folder(path) => self.controls.folders(ui, path),
                Step::Search(search) => {
                    let passed = self.passed.get(&node);
                    self.controls.search(ui, node, search, passed);
                }
                Step::These(these) => {
                    let nodes = with_commas(these.names.len() as u64);
                    let some: Vec<&str> = these.names.iter().take(20).map(String::as_str).collect();
                    ui.label(format!("{}: {nodes} nodes", these.what))
                        .on_hover_text(some.join("\n"));
                }
                Step::Near(grow) => show_grow(ui, grow, "keep the selection"),
                Step::Grow(grow) => show_grow(ui, grow, "keep where it began"),
                Step::Combine(how) => {
                    let choices = [
                        (Combine::Both, "in both"),
                        (Combine::Either, "in either"),
                        (Combine::FirstOnly, "only in the first"),
                    ];
                    choice(ui, "combine", how, &choices);
                }
                Step::Invert => {}
                step if is_off && step.is_settings() => self.show_resting(step, ui),
                Step::Layout => self.controls.layout(ui),
                Step::Timeline => self.controls.timeline_tool(ui),
                Step::Analyze(analysis) => self.controls.analysis(ui, *analysis),
                Step::Link(linker) => self.controls.linker(ui, linker),
                Step::History(system) => self.controls.history(ui, system),
                Step::Table(columns) => {
                    self.controls
                        .table(ui, columns, self.narrow.contains(&node))
                }
                Step::Show(show) => {
                    show_result(ui, show);
                    if !matches!(show, Show::Color(_)) {
                        self.controls.links_shown(ui);
                    }
                }
            }
            match (self.outcomes.get(&node), &snarl[node]) {
                // It says so itself.
                (_, Step::Search(_)) => {}
                (Some(Err(problem)), _) => {
                    ui.colored_label(ui.visuals().warn_fg_color, problem);
                }
                (Some(Ok(count)), Step::Show(_)) => {
                    let mut text = format!("{} nodes", with_commas(*count as u64));
                    let wires = snarl.in_pin(InPinId { node, input: 0 }).remotes.len();
                    if wires > 1 {
                        // One can be hidden behind the tools in between.
                        text += &format!(" from {wires} wires");
                    }
                    ui.weak(text);
                }
                _ => {}
            }
        });
    }

    fn connect(&mut self, from: &OutPin, to: &InPin, snarl: &mut Snarl<Step>) {
        join(snarl, from.id, to.id);
    }

    /// A wire was right-clicked. That has a menu here, instead of taking it out.
    fn disconnect(&mut self, from: &OutPin, to: &InPin, _: &mut Snarl<Step>) {
        self.wire_clicked = Some((from.id, to.id));
    }

    fn has_graph_menu(&mut self, _: egui::Pos2, _: &mut Snarl<Step>) -> bool {
        !self.is_on_wire
    }

    /// The place it's given is the menu's, which can be anywhere there's room for that.
    fn show_graph_menu(&mut self, _: egui::Pos2, ui: &mut egui::Ui, snarl: &mut Snarl<Step>) {
        if let Some(step) = choose_step(ui, self.offers, |s| can_add(snarl, s)) {
            snarl.insert_node(snap(self.menu_at), step);
            self.was_placed = true;
        }
    }

    fn has_dropped_wire_menu(&mut self, _: AnyPins, _: &mut Snarl<Step>) -> bool {
        true
    }

    /// Add a tool where a wire was let go of, and connect it.
    fn show_dropped_wire_menu(
        &mut self,
        _: egui::Pos2,
        ui: &mut egui::Ui,
        from: AnyPins,
        snarl: &mut Snarl<Step>,
    ) {
        match from {
            AnyPins::Out(pins) => {
                if let Some(step) =
                    choose_step(ui, self.offers, |s| s.inputs() > 0 && can_add(snarl, s))
                {
                    // Its dot goes where the wire ended.
                    let node = snarl.insert_node(snap(self.menu_at - FIRST_DOT), step);
                    self.was_placed = true;
                    let to = InPinId { node, input: 0 };
                    pins.iter().for_each(|&from| join(snarl, from, to));
                }
            }
            AnyPins::In(pins) => {
                if let Some(step) =
                    choose_step(ui, self.offers, |s| s.has_output() && can_add(snarl, s))
                {
                    let dot = egui::vec2(room_for(&step).x - FIRST_DOT.x, FIRST_DOT.y);
                    let node = snarl.insert_node(snap(self.menu_at - dot), step);
                    self.was_placed = true;
                    let from = OutPinId { node, output: 0 };
                    pins.iter().for_each(|&to| join(snarl, from, to));
                }
            }
        }
    }

    fn final_node_rect(
        &mut self,
        node: NodeId,
        rect: egui::Rect,
        _: &mut egui::Ui,
        _: &mut Snarl<Step>,
    ) {
        self.sizes.insert(node, rect.size());
        self.rects.insert(node, rect);
    }

    fn has_node_menu(&mut self, _: &Step) -> bool {
        true
    }

    fn show_node_menu(
        &mut self,
        node: NodeId,
        _: &[InPin],
        _: &[OutPin],
        ui: &mut egui::Ui,
        snarl: &mut Snarl<Step>,
    ) {
        if let Some(step) = choose_injected(ui, snarl, self.offers) {
            self.change = Some(Change::Beside(node, step));
        }
        if can_add(snarl, &snarl[node]) && ui.button("Duplicate").clicked() {
            if let Some(old) = snarl.get_node_info(node) {
                let (at, step) = (old.pos + egui::vec2(40.0, 40.0), old.value.clone());
                let copy = snarl.insert_node(at, step);
                if let Some(&color) = self.colors.get(&node) {
                    self.colors.insert(copy, color);
                }
                if self.narrow.contains(&node) {
                    self.narrow.insert(copy);
                }
                if self.off.contains(&node) {
                    self.off.insert(copy);
                }
            }
            ui.close();
        }
        let word = match self.off.contains(&node) {
            true => "Switch On",
            false => "Switch Off",
        };
        if ui.button(word).clicked() {
            self.switch(node);
            ui.close();
        }
        if ui.button("Delete").clicked() {
            self.removed.push(node);
            ui.close();
        }
    }

    fn current_transform(&mut self, to_screen: &mut TSTransform, _: &mut Snarl<Step>) {
        match self.fit {
            Some(fit) => *to_screen = fit,
            None => to_screen.translation += self.shift,
        }
        *self.to_screen = *to_screen;
    }
}

impl Viewer<'_> {
    /// The buttons in a tool's title, from right to left. The two that all tools have come
    /// first, so they're always in the same place.
    fn show_buttons(&mut self, node: NodeId, ui: &mut egui::Ui, snarl: &mut Snarl<Step>) {
        if ui.small_button("×").on_hover_text("Delete it").clicked() {
            self.removed.push(node);
        }
        if switch(ui, !self.off.contains(&node)) {
            self.switch(node);
        }
        if let Step::Table(all) = &mut snarl[node] {
            let button = ui.small_button("+").on_hover_text("Add another column");
            if button.clicked() {
                all.push(Conversion::default());
                self.has_grown = true;
            }
            let (sign, hint) = match self.narrow.contains(&node) {
                true => ("»", "Show the new columns"),
                false => ("«", "Hide the new columns, to save room"),
            };
            if ui.small_button(sign).on_hover_text(hint).clicked() && !self.narrow.remove(&node) {
                self.narrow.insert(node);
            }
        }
        if let Step::Where(test) = &mut snarl[node] {
            let button = ui.small_button("+").on_hover_text("Add another test");
            if button.clicked() {
                // Most likely about the same thing.
                test.more.push(Where {
                    field: test.field.clone(),
                    test: test.test,
                    ..Where::default()
                });
                self.has_grown = true;
            }
        }
        if snarl[node].can_color() {
            let mut color = self.colors.get(&node).copied();
            if color_button(ui, &mut color) {
                match color {
                    Some(color) => self.colors.insert(node, color),
                    None => self.colors.remove(&node),
                };
            }
        }
    }

    /// The color of the dot that wires leave a tool from, and of the wires there.
    fn dot_color(&self, node: NodeId, snarl: &Snarl<Step>) -> egui::Color32 {
        let color = match &snarl[node] {
            _ if self.off.contains(&node) => None,
            Step::Appearance(look) => match look.color {
                ColorBy::Custom(color) => Some(color),
                _ => None,
            },
            step if step.can_color() => self.colors.get(&node).copied(),
            _ => None,
        };
        color.map_or(DOT, |[r, g, b]| egui::Color32::from_rgb(r, g, b))
    }

    /// Faint dots along every wire, and the room each takes. `pin` says where the ends are.
    fn hidden_wires(
        &self,
        snarl: &Snarl<Step>,
        pin: impl Fn(AnyPin) -> Option<egui::Pos2>,
    ) -> Vec<(egui::Rect, Vec<egui::Shape>)> {
        // The same size on screen however far away the tools are.
        let size = 1.0 / self.to_screen.scaling;
        let wires = snarl.wires().filter_map(|(from, to)| {
            let points = curve(pin(AnyPin::Out(from))?, pin(AnyPin::In(to))?);
            let room = egui::Rect::from_points(&points);
            let start = self.dot_color(from.node, snarl);
            let mut dots = egui::Shape::dotted_line(&points, DOT, 6.0 * size, size);
            let last = dots.len().max(2) - 1;
            for (i, dot) in dots.iter_mut().enumerate() {
                if let egui::Shape::Circle(dot) = dot {
                    // Wires go from one dot's color to the other's.
                    let color = start.lerp_to_gamma(DOT, i as f32 / last as f32);
                    dot.fill = color.gamma_multiply(HIDDEN);
                }
            }
            Some((room.expand(size), dots))
        });
        wires.collect()
    }

    /// Show the wires that go behind a tool, below everything that's in it.
    fn show_hidden_behind(&self, ui: &egui::Ui, node: NodeId) {
        if let Some(rect) = self.rects.get(&node) {
            self.show_hidden(ui, *rect);
        }
    }

    fn show_hidden(&self, ui: &egui::Ui, within: egui::Rect) {
        let painter = ui.painter().with_clip_rect(within);
        for (_, dots) in self
            .hidden
            .iter()
            .filter(|(room, _)| room.intersects(within))
        {
            painter.extend(dots.iter().cloned());
        }
    }

    /// Switch a tool off, or on again.
    fn switch(&mut self, node: NodeId) {
        if !self.off.remove(&node) {
            self.off.insert(node);
        }
    }

    /// Show where nodes were, or the time, in a tool for that that's off.
    fn show_resting(&mut self, step: &Step, ui: &mut egui::Ui) {
        let c = &mut self.controls;
        let looks = c.looks.clone();
        match step {
            Step::Layout => {
                if let Some(kept) = &c.resting.layout {
                    c.looks = kept.clone();
                }
                c.layout(ui);
            }
            _ => {
                let mut columns = c.dataset.network.columns.iter();
                if let Some(kept) = &mut c.resting.time
                    && let Some(at) = columns.position(|column| column.name == kept.column)
                {
                    c.looks.time = Some(kept.column.clone());
                    c.timeline = kept.timeline.take();
                    if let Some(t) = &mut c.timeline {
                        t.column = at;
                    }
                }
                c.timeline_tool(ui);
                let shown = c.timeline.take();
                if let Some(kept) = &mut c.resting.time
                    && shown.is_some()
                {
                    kept.timeline = shown;
                }
            }
        }
        c.looks = looks;
    }

    /// How many nodes come out.
    fn show_count(&self, ui: &mut egui::Ui, count: usize) {
        // As wide as the highest count, so tools keep their size as counts change.
        let widest = with_commas(self.network.names.len() as u64).len();
        // Ordinary spaces at the start of a line would be left out.
        let count = format!("{:>widest$}", with_commas(count as u64));
        ui.label(count.replace(' ', "\u{a0}"))
            .on_hover_text("How many nodes it passes on");
    }

    /// All that a filter tool tests.
    fn show_tests(&mut self, ui: &mut egui::Ui, test: &mut Where) {
        self.show_test(ui, test);
        let mut removed = None;
        for (i, other) in test.more.iter_mut().enumerate() {
            ui.push_id(i, |ui| {
                ui.horizontal(|ui| {
                    let word = if test.any { "or" } else { "and" };
                    let hint = "Click to change between \"and\" and \"or\", for the whole tool";
                    if ui.small_button(word).on_hover_text(hint).clicked() {
                        test.any = !test.any;
                    }
                    if ui
                        .small_button("×")
                        .on_hover_text("Drop this test")
                        .clicked()
                    {
                        removed = Some(i);
                    }
                });
                self.show_test(ui, other);
            });
        }
        if let Some(i) = removed {
            test.more.remove(i);
        }
    }

    /// One thing that a filter tool tests.
    fn show_test(&mut self, ui: &mut egui::Ui, test: &mut Where) {
        let d = self.controls.dataset;
        let before = test.field.clone();
        let shown = match &test.field {
            Field::Name => &d.names_are,
            Field::Links => "links",
            Field::Selected => "selected",
            Field::Pinned => "pinned",
            Field::Column(name) => name,
        };
        egui::ComboBox::from_id_salt("field")
            .selected_text(shown.to_string())
            .width(170.0)
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut test.field, Field::Links, "links");
                ui.selectable_value(&mut test.field, Field::Pinned, "pinned")
                    .on_hover_text("Nodes that have a pin");
                ui.selectable_value(&mut test.field, Field::Selected, "selected")
                    .on_hover_text("Nodes that are selected, or in the selected folder");
                let widest = details::widest(&d.network.columns);
                for (_, column) in d.listed() {
                    // Any data has names, so a graph that goes by those works everywhere. As
                    // numbers they're a column, to compare with "at least" and such.
                    let is_text = matches!(column.values, Values::Text(_));
                    let field = match column.name == d.names_are && is_text {
                        true => Field::Name,
                        false => Field::Column(column.name.clone()),
                    };
                    let is_it = test.field == field;
                    if details::line(ui, is_it, &column.name, column.values.example(), widest) {
                        test.field = field;
                    }
                }
            });
        let place = match &test.field {
            Field::Column(name) => self.network.columns.iter().position(|c| c.name == *name),
            _ => None,
        };
        let values = place.map(|i| &self.network.columns[i].values);
        let choices: &[(Test, &str)] = match (&test.field, values) {
            (Field::Links, _) | (_, Some(Values::Number(_))) => &[
                (Test::AtLeast, "at least"),
                (Test::AtMost, "at most"),
                (Test::Is, "is"),
                (Test::Known, "is known"),
            ],
            (_, Some(Values::Time(_))) => &[
                (Test::Is, "in"),
                (Test::AtLeast, "from"),
                (Test::AtMost, "until"),
                (Test::Known, "is known"),
            ],
            _ => &[
                (Test::Is, "is"),
                (Test::Contains, "contains"),
                (Test::StartsWith, "starts with"),
                (Test::Within, "is in folder"),
                (Test::Known, "is known"),
            ],
        };
        if test.field != before {
            // What was typed was about something else.
            test.value.clear();
            let is_category = place.is_some_and(|i| self.summaries[i].kind == Kind::Category);
            test.test = match choices[0].0 {
                Test::Is
                    if values.is_none()
                        || (!is_category && matches!(values, Some(Values::Text(_)))) =>
                {
                    Test::Contains
                }
                first => first,
            };
        }
        if !test.compares() {
            ui.horizontal(|ui| {
                ui.checkbox(&mut test.not, "not");
                let hint = "Lists all pins, with their notes";
                if test.field == Field::Pinned
                    && ui.small_button("List").on_hover_text(hint).clicked()
                {
                    self.controls.wish = Some(Wish::ShowPins);
                }
            });
            return;
        }
        ui.horizontal(|ui| {
            ui.checkbox(&mut test.not, "not");
            choice(ui, "test", &mut test.test, choices);
            if test.test == Test::Known {
                return;
            }
            let hint = match values {
                Some(Values::Time(_)) => "2020-03",
                Some(Values::Number(_)) => "a number",
                None if test.field == Field::Links => "a number",
                _ => "text",
            };
            let input = egui::TextEdit::singleline(&mut test.value);
            // Tools tell what's in them that there's hardly any room, but they grow.
            let size = egui::vec2(120.0, ui.spacing().interact_size.y);
            ui.add_sized(size, input.hint_text(hint));
            if let Some(Values::Text(values)) = values {
                egui::ComboBox::from_id_salt("values")
                    .selected_text("")
                    .width(8.0)
                    .height(260.0)
                    .show_ui(ui, |ui| {
                        // If there are too many for a list, those that most nodes have.
                        let mut common = values.commonest();
                        common.truncate(MOST_VALUES);
                        common.sort_by(|(a, _), (b, _)| alphabetical(a, b));
                        for (value, count) in common {
                            let line = format!("{value} ({})", with_commas(count as u64));
                            let is_it = test.value == value;
                            if ui.selectable_label(is_it, line).clicked() {
                                test.value = value.into();
                            }
                        }
                    });
            }
        });
    }
}

fn show_grow(ui: &mut egui::Ui, grow: &mut Grow, keep: &str) {
    let choices = [
        (Follow::Links, "any link"),
        (Follow::Needs, "to what's needed"),
        (Follow::NeededBy, "to what needs it"),
    ];
    choice(ui, "along", &mut grow.along, &choices);
    ui.horizontal(|ui| {
        let steps = egui::DragValue::new(&mut grow.steps).range(0..=99);
        ui.add(steps.custom_formatter(|n, _| match n as u32 {
            0 => "all the way".into(),
            1 => "1 link far".into(),
            n => format!("{n} links far"),
        }))
        .on_hover_text("Drag, or click and type. 0 goes all the way.");
    });
    ui.checkbox(&mut grow.keep, keep);
}

fn show_result(ui: &mut egui::Ui, show: &mut Show) {
    let mut color = match show {
        Show::Color(color) => *color,
        _ => [255, 215, 74],
    };
    ui.horizontal(|ui| {
        let choices = [
            (Show::FadeRest, "fade the rest"),
            (Show::HideRest, "hide the rest"),
            (Show::Color(color), "color these"),
        ];
        choice(ui, "result", show, &choices);
        if matches!(show, Show::Color(_)) && ui.color_edit_button_srgb(&mut color).changed() {
            *show = Show::Color(color);
        }
    });
}

/// A list to choose one thing from.
fn choice<T: Copy + PartialEq>(ui: &mut egui::Ui, id: &str, now: &mut T, all: &[(T, &str)]) {
    let shown = all.iter().find(|(value, _)| value == now);
    egui::ComboBox::from_id_salt(id)
        .selected_text(shown.map_or("", |(_, text)| text))
        .show_ui(ui, |ui| {
            let mut all = all.to_vec();
            all.sort_by(|(_, a), (_, b)| alphabetical(a, b));
            for (value, text) in all {
                ui.selectable_value(now, value, text);
            }
        });
}

/// What wires are attached to.
struct Dot(PinInfo, Option<AnyPin>);

impl Dot {
    /// Remember where it is, for tools that are dragged over its wires.
    fn of(self, pin: AnyPin) -> Self {
        Self(self.0, Some(pin))
    }
}

fn dot() -> Dot {
    dot_in(DOT)
}

fn dot_in(color: egui::Color32) -> Dot {
    Dot(
        PinInfo::circle().with_fill(color).with_wire_color(color),
        None,
    )
}

impl SnarlPin for Dot {
    fn draw(
        self,
        snarl_style: &SnarlStyle,
        style: &egui::Style,
        rect: egui::Rect,
        painter: &egui::Painter,
    ) -> PinWireInfo {
        // The library doesn't tell when someone drags a wire, but that always begins here.
        let ctx = painter.ctx();
        if let Some(pressed) = ctx.input(|i| i.pointer.press_origin()) {
            let to_tools = ctx.layer_transform_from_global(painter.layer_id());
            let pressed = to_tools.map_or(pressed, |to_tools| to_tools * pressed);
            if rect.contains(pressed) {
                ctx.data_mut(|data| data.insert_temp(wire_dragged(), true));
            }
        }
        if let Some(pin) = self.1 {
            ctx.data_mut(|data| data.insert_temp(pin_place(pin), rect.center()));
        }
        self.0.draw(snarl_style, style, rect, painter)
    }
}

/// Either end of a wire.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum AnyPin {
    Out(OutPinId),
    In(InPinId),
}

/// Under what the place of a dot is remembered.
fn pin_place(pin: AnyPin) -> egui::Id {
    egui::Id::unique(("place of a dot", pin))
}

/// Points along the wire between two dots, about where the library draws it.
fn curve(from: egui::Pos2, to: egui::Pos2) -> Vec<egui::Pos2> {
    // It leaves and arrives level, for a third of a tool or less if the dots are close.
    let level = 45.0_f32.min(from.distance(to) / 6.0);
    let (a, b) = (from + egui::vec2(level, 0.0), to - egui::vec2(level, 0.0));
    let bend = if a.x <= b.x {
        (b - a).normalized() * level
    } else {
        // To the next row, it first goes up or down.
        egui::vec2(0.0, level * (b.y - a.y).signum())
    };
    let bends = [from, a, a + bend, b - bend, b, to];
    let point = |i: usize| {
        // Halfway between halfway points, and so on, or any other share: that's a Bézier curve.
        let mut points = bends;
        for left in (1..points.len()).rev() {
            for k in 0..left {
                points[k] = points[k].lerp(points[k + 1], i as f32 / 64.0);
            }
        }
        points[0]
    };
    (0..=64).map(point).collect()
}

/// How far a place is from the line between two others.
fn away(at: egui::Pos2, a: egui::Pos2, b: egui::Pos2) -> f32 {
    let along = b - a;
    let share = (at - a).dot(along) / along.length_sq().max(f32::MIN_POSITIVE);
    at.distance(a + along * share.clamp(0.0, 1.0))
}

/// Mark a wire. It goes over tools, or it couldn't be seen behind one that's dragged onto it.
fn mark_wire(ui: &egui::Ui, canvas: egui::Rect, points: Vec<egui::Pos2>) {
    let layer = egui::LayerId::new(egui::Order::Middle, egui::Id::unique("marked wire"));
    let painter = ui.ctx().layer_painter(layer).with_clip_rect(canvas);
    let color = ui.visuals().selection.stroke.color;
    painter.line(points, egui::Stroke::new(4.0, color));
}

/// Where to remember that a wire is being dragged.
fn wire_dragged() -> egui::Id {
    egui::Id::unique("wire dragged")
}

/// Shows the color that a tool gives, or an empty ring, and lets it be chosen. Returns
/// whether it changed.
fn color_button(ui: &mut egui::Ui, color: &mut Option<[u8; 3]>) -> bool {
    let before = *color;
    let button = dot_button(ui, *color).on_hover_text("Color the nodes that it passes on");
    egui::Popup::menu(&button)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            for row in COLORS.chunks(8) {
                ui.horizontal(|ui| {
                    for choice in row {
                        if dot_button(ui, Some(*choice)).clicked() {
                            *color = Some(*choice);
                            ui.close();
                        }
                    }
                });
            }
            ui.separator();
            ui.menu_button("Other", |ui| {
                let [r, g, b] = color.unwrap_or(COLORS[0]);
                let mut other = egui::Color32::from_rgb(r, g, b);
                let opaque = egui::color_picker::Alpha::Opaque;
                if egui::color_picker::color_picker_color32(ui, &mut other, opaque) {
                    *color = Some([other.r(), other.g(), other.b()]);
                }
            });
            if ui
                .add_enabled(color.is_some(), egui::Button::new("No Color"))
                .clicked()
            {
                *color = None;
                ui.close();
            }
        });
    *color != before
}

/// A round button in a color, or a ring without one.
fn dot_button(ui: &mut egui::Ui, color: Option<[u8; 3]>) -> egui::Response {
    let (rect, button) = ui.allocate_exact_size(egui::vec2(18.0, 18.0), egui::Sense::click());
    let line = ui.style().interact(&button).fg_stroke;
    let radius = 6.0;
    match color {
        Some([r, g, b]) => {
            let fill = egui::Color32::from_rgb(r, g, b);
            ui.painter().circle_filled(rect.center(), radius, fill);
            if button.hovered() {
                ui.painter()
                    .circle_stroke(rect.center(), radius + 1.5, line);
            }
        }
        None => {
            ui.painter().circle_stroke(rect.center(), radius, line);
        }
    }
    button
}

/// Whether a wire comes straight from a tool that begins with everything, apart from
/// tools that let everything through on the way.
fn is_everything(snarl: &Snarl<Step>, from: OutPinId) -> bool {
    let step = &snarl[from.node];
    let input = InPinId {
        node: from.node,
        input: 0,
    };
    let before = || snarl.in_pin(input).remotes;
    // Without wires, those pass on everything too.
    *step == Step::Data || (step.is_passing() && before().iter().all(|w| is_everything(snarl, *w)))
}

/// Connect two tools, unless that would go around in a circle. A result takes any number
/// of wires, and so do tools for settings and looks. Elsewhere a new one replaces the old, unless there
/// are several already.
fn join(snarl: &mut Snarl<Step>, from: OutPinId, to: InPinId) {
    let (filter, ids) = to_filter(snarl);
    let number = |node| ids.iter().position(|id| *id == node);
    let (Some(a), Some(b)) = (number(from.node), number(to.node)) else {
        return;
    };
    if !filter.would_loop(a, b) {
        let old = snarl.in_pin(to).remotes;
        if !snarl[to.node].takes_many() && old.len() < 2 {
            snarl.drop_inputs(to);
        }
        snarl.connect(from, to);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn has_one_search_ready_and_filters_around_it() {
        let mut tools = Tools::default();
        tools.start_search();
        tools.start_search();
        assert_eq!(tools.searches(), [Search::default()]);
        // A folder that's picked comes after it, and picking another changes that tool.
        let folder = |path: &str| Pick::Folder(path.into());
        tools.pick(&folder("a"));
        tools.pick(&folder("b"));
        assert_eq!(tools.picked_folder(), Some("b"));
        assert_eq!(tools.last_filters().0.len(), 2);
        // It's still there after saving.
        let mut view = std::collections::BTreeMap::new();
        tools.save(&mut |name: &str, value| {
            view.insert(name.to_string(), value);
        });
        assert_eq!(Tools::restore(&view).searches().len(), 1);
    }

    /// Tools with nothing between the start and the end.
    fn plain() -> Tools {
        Tools::new(Filter::new())
    }

    fn wires(tools: &Tools) -> Vec<(usize, usize, usize)> {
        let (filter, _) = to_filter(&tools.snarl);
        assert_eq!(filter.check(), Ok(()));
        filter
            .wires
            .iter()
            .map(|w| (w.from, w.to, w.input))
            .collect()
    }

    #[test]
    fn a_new_tool_goes_before_the_end() {
        let mut tools = plain();
        assert_eq!(wires(&tools), [(0, 1, 0)]);
        tools.add(Step::Where(Where::default()));
        assert_eq!(wires(&tools), [(2, 1, 0), (0, 2, 0)]);
        // These have no clear place, so they're left loose.
        tools.add(Step::Data);
        tools.add(Step::Show(Show::HideRest));
        tools.add(Step::Invert);
        assert_eq!(wires(&tools), [(2, 1, 0), (0, 2, 0)]);
    }

    #[test]
    fn analyses_let_picks_through() {
        let mut tools = plain();
        let folder = Pick::Folder("src".into());
        tools.pick(&folder);
        // The analysis works on what was picked, and picking again still takes it out.
        tools.add_analysis(Analysis::KeyNodes);
        tools.add_analysis(Analysis::KeyNodes);
        assert_eq!(wires(&tools), [(3, 1, 0), (0, 2, 0), (2, 3, 0)]);
        assert!(tools.is_picked(&folder));
        tools.pick(&folder);
        assert!(!tools.is_picked(&folder));
        assert!(tools.has_analysis(Analysis::KeyNodes));
    }

    #[test]
    fn older_projects_get_tools_for_what_was_found() {
        let mut tools = plain();
        tools.pick(&Pick::Folder("src".into()));
        let mut view = view_of(&tools);
        view.remove(HAS_ANALYSES);
        view.insert("communities".into(), "found community".into());
        view.insert("layers 0".into(), "layer".into());
        let tools = Tools::restore(&view);
        assert!(
            tools.has_analysis(Analysis::Communities) && tools.has_analysis(Analysis::Dependencies)
        );
        assert!(!tools.has_analysis(Analysis::Odd));
        // Both looked at all nodes, so nothing is left out before them.
        for analysis in [Analysis::Communities, Analysis::Dependencies] {
            let mut before = tools.before_analysis(analysis).into_iter();
            assert!(before.all(|b| !matches!(tools.snarl[b], Step::Where(_))));
        }
        assert!(tools.undo.is_empty() && tools.is_picked(&Pick::Folder("src".into())));
    }

    #[test]
    fn analyses_run_by_themselves_only_if_that_ends() {
        let maker = |column: &str| match column {
            "found community" => Some(Analysis::Communities),
            "paths" => Some(Analysis::KeyNodes),
            _ => None,
        };
        let settles =
            |tools: &Tools, analysis| tools.settles(analysis, Some("found community"), maker);
        let mut tools = plain();
        tools.add_analysis(Analysis::Communities);
        tools.pick(&Pick::Community("found community".into(), "1".into()));
        tools.add_analysis(Analysis::KeyNodes);
        tools.add_analysis(Analysis::Odd);
        // Each only needs what comes before it.
        for analysis in [Analysis::Communities, Analysis::KeyNodes, Analysis::Odd] {
            assert!(settles(&tools, analysis), "{analysis:?}");
        }
        // Keeping nodes by what a later analysis finds would go around and around.
        tools.add_first(Step::Where(Where {
            field: Field::Column("paths".into()),
            ..Where::default()
        }));
        assert!(!settles(&tools, Analysis::KeyNodes));
        assert!(!settles(&tools, Analysis::Communities));
    }

    #[test]
    fn wires_replace_each_other_and_never_loop() {
        let mut tools = plain();
        tools.add(Step::Invert);
        let ids = to_filter(&tools.snarl).1;
        let out = |i: usize, output| OutPinId {
            node: ids[i],
            output,
        };
        let input = |i: usize| InPinId {
            node: ids[i],
            input: 0,
        };
        let into = |tools: &Tools| tools.snarl.in_pin(input(2)).remotes;
        join(&mut tools.snarl, out(0, 0), input(2));
        assert_eq!(into(&tools), [out(0, 0)]);
        join(&mut tools.snarl, out(2, 0), input(2));
        assert_eq!(into(&tools), [out(0, 0)]);
    }

    /// Keeps what's selected, or what has a pin.
    fn only(field: Field) -> Step {
        Step::Where(Where {
            field,
            ..Where::default()
        })
    }

    #[test]
    fn results_take_several_wires() {
        let mut tools = plain();
        let ids = to_filter(&tools.snarl).1;
        let mut insert = |field| tools.snarl.insert_node(egui::Pos2::ZERO, only(field));
        let (selected, pinned) = (insert(Field::Selected), insert(Field::Pinned));
        let out = |node| OutPinId { node, output: 0 };
        let input = |node| InPinId { node, input: 0 };
        for node in [selected, pinned] {
            join(&mut tools.snarl, out(ids[0]), input(node));
        }
        let ends = |tools: &Tools| -> Vec<(usize, usize)> {
            wires(tools).iter().map(|w| (w.0, w.1)).collect()
        };
        // Every wire stays, even beside one with everything, until someone takes it out.
        let end = input(ids[1]);
        join(&mut tools.snarl, out(pinned), end);
        assert_eq!(ends(&tools), [(0, 1), (3, 1), (0, 2), (0, 3)]);
        tools.snarl.disconnect(out(ids[0]), end);
        join(&mut tools.snarl, out(selected), end);
        join(&mut tools.snarl, out(selected), end);
        assert_eq!(ends(&tools), [(2, 1), (3, 1), (0, 2), (0, 3)]);
        assert_eq!(
            to_filter(&Tools::restore(&view_of(&tools)).snarl).0.wires,
            to_filter(&tools.snarl).0.wires
        );

        // A pick is about all of it, so it takes over both, and gives them back.
        let folder = Pick::Folder("src".into());
        tools.pick(&folder);
        assert_eq!(ends(&tools), [(4, 1), (0, 2), (0, 3), (2, 4), (3, 4)]);
        assert!(tools.is_picked(&folder));
        // Without a folder it stays, and lets everything through.
        tools.pick(&folder);
        assert_eq!(tools.picked_folder(), None);
        let node = tools.last_filters().0[0];
        assert!(tools.snarl[node].is_passing());
        tools.take_out(node);
        assert_eq!(ends(&tools), [(2, 1), (3, 1), (0, 2), (0, 3)]);
    }

    #[test]
    fn injecting_splits_a_wire() {
        let mut tools = plain();
        tools.add(Step::Invert);
        let ids = tools.filter().1;
        let out = |i: usize| OutPinId {
            node: ids[i],
            output: 0,
        };
        let input = |i: usize| InPinId {
            node: ids[i],
            input: 0,
        };
        // Into one wire of two.
        tools.snarl.connect(out(0), input(1));
        assert_eq!(wires(&tools), [(0, 1, 0), (2, 1, 0), (0, 2, 0)]);
        tools.inject(out(0), Some(input(1)), Step::Layout);
        assert_eq!(wires(&tools), [(2, 1, 0), (3, 1, 0), (0, 2, 0), (0, 3, 0)]);
        // After a tool, and so into all of its wires.
        tools.inject_beside(ids[0], Step::Timeline);
        let all = [(2, 1, 0), (3, 1, 0), (4, 2, 0), (4, 3, 0), (0, 4, 0)];
        assert_eq!(wires(&tools), all);
        // Nothing comes after the result, so that goes before it.
        tools.inject_beside(ids[1], Step::Timeline);
        assert_eq!(tools.snarl.in_pin(input(1)).remotes.len(), 1);
        assert_eq!(tools.filter().0.wires.len(), 6);
        // A tool without wires gets one to the new tool.
        let alone = tools.snarl.insert_node(egui::Pos2::ZERO, Step::Invert);
        tools.inject_beside(alone, Step::Where(Where::default()));
        let from = OutPinId {
            node: alone,
            output: 0,
        };
        assert_eq!(tools.snarl.out_pin(from).remotes.len(), 1);
    }

    #[test]
    fn injecting_makes_room_only_if_it_has_to() {
        let mut tools = plain();
        let ids = tools.filter().1;
        let at = |tools: &Tools, id| tools.snarl.get_node_info(id).unwrap().pos.x;
        let before = at(&tools, ids[1]);
        tools.inject_beside(ids[0], Step::Invert);
        let after = at(&tools, ids[1]);
        assert!(after > before);
        // With plenty of it, the end stays where it is.
        tools.snarl.get_node_info_mut(ids[1]).unwrap().pos.x = 5_000.0;
        let middle = tools.filter().1[2];
        tools.inject_beside(middle, Step::Invert);
        assert_eq!(at(&tools, ids[1]), 5_000.0);
    }

    #[test]
    fn taking_out_one_branch_leaves_the_other() {
        let mut tools = plain();
        // One that keeps everything would give way to the other.
        tools.add(Step::Where(Where {
            value: "a".into(),
            ..Where::default()
        }));
        let start = to_filter(&tools.snarl).1[0];
        let end = to_filter(&tools.snarl).1[1];
        let other = tools.snarl.insert_node(egui::Pos2::ZERO, Step::Invert);
        let out = |node| OutPinId { node, output: 0 };
        let input = |node| InPinId { node, input: 0 };
        join(&mut tools.snarl, out(start), input(other));
        join(&mut tools.snarl, out(other), input(end));
        assert_eq!(wires(&tools), [(2, 1, 0), (3, 1, 0), (0, 2, 0), (0, 3, 0)]);
        tools.take_out(other);
        assert_eq!(wires(&tools), [(2, 1, 0), (0, 2, 0)]);
        // The last one leaves the usual wire.
        tools.take_out(to_filter(&tools.snarl).1[2]);
        assert_eq!(wires(&tools), [(0, 1, 0)]);
    }

    #[test]
    fn repositories_get_a_tool_for_folders_once() {
        let mut tools = Tools::default();
        tools.have_folders(&view_of(&tools));
        tools.have_folders(&view_of(&tools));
        let folders = |tools: &Tools| {
            let steps = tools.snarl.nodes();
            steps.filter(|s| matches!(s, Step::Folder(_))).count()
        };
        assert_eq!((folders(&tools), tools.undo.len()), (1, 0));
        // It comes first, and picking a folder elsewhere uses it.
        tools.pick(&Pick::Folder("src".into()));
        assert_eq!((folders(&tools), tools.picked_folder()), (1, Some("src")));
        // Taken out on purpose, it stays out.
        let node = tools.last_filters().0[0];
        tools.take_out(node);
        tools.add(Step::Invert);
        let view = view_of(&tools);
        let mut again = Tools::restore(&view);
        again.have_folders(&view);
        assert_eq!(folders(&again), 0);
    }

    #[test]
    fn dragged_tools_go_from_line_to_line() {
        let mut tools = Tools::default();
        let id = tools.filter().1[0];
        let place = |tools: &Tools| tools.snarl.get_node_info(id).unwrap().pos;
        let mut drag = |x: f32, is_held| {
            let before = HashMap::from([(id, place(&tools))]);
            tools.snarl.get_node_info_mut(id).unwrap().pos.x += x;
            tools.keep_on_grid(&before, is_held, |_| None);
            (place(&tools).x, tools.by_hand)
        };
        // Small steps add up.
        assert_eq!(drag(6.0, true), (0.0, true));
        assert_eq!(drag(6.0, true), (20.0, true));
        assert_eq!(drag(6.0, false), (20.0, true));
        // After letting go, it begins again from there.
        assert_eq!(drag(9.0, true), (20.0, true));
    }

    #[test]
    fn tools_go_into_the_wire_they_are_dropped_on() {
        let mut tools = plain();
        let wired = wires(&tools).len();
        let (from, to) = tools.snarl.wires().next().unwrap();
        let at = |tools: &Tools, id| tools.snarl.get_node_info(id).unwrap().pos;
        let (a, b) = (at(&tools, from.node), at(&tools, to.node));
        // Any other wire is out of reach.
        let pin = move |pin| match pin {
            AnyPin::Out(p) if p == from => Some(a),
            AnyPin::In(p) if p == to => Some(b),
            _ => None,
        };
        let far = egui::pos2(0.0, 5_000.0);
        let new = tools.snarl.insert_node(far, Step::Invert);
        let drag = |tools: &mut Tools, id, to: egui::Pos2, is_held| {
            let before = HashMap::from([(id, at(tools, id))]);
            tools.snarl.get_node_info_mut(id).unwrap().pos = to;
            tools.keep_on_grid(&before, is_held, pin);
        };
        drag(&mut tools, new, far + egui::vec2(40.0, 0.0), true);
        assert_eq!(tools.over_wire, None);
        drag(&mut tools, new, a, true);
        assert_eq!(tools.over_wire, Some((from, to)));
        assert_eq!(
            wires(&tools).len(),
            wired,
            "nothing changes until it's let go"
        );
        drag(&mut tools, new, a, false);
        assert_eq!((tools.over_wire, tools.by_hand), (None, false));
        assert_eq!(wires(&tools).len(), wired + 1);
        assert_eq!(tools.snarl.in_pin(to).remotes[0].node, new);
        // One that's on a wire stays on it.
        drag(&mut tools, new, a + egui::vec2(60.0, 0.0), true);
        assert_eq!(tools.over_wire, None);
    }

    #[test]
    fn wires_are_found_from_nearby() {
        let mut tools = plain();
        let (from, to) = tools.snarl.wires().next().unwrap();
        // Apart from all tools, and slanted.
        let (a, b) = (egui::pos2(0.0, 5_000.0), egui::pos2(600.0, 5_200.0));
        let pin = |pin| match pin {
            AnyPin::Out(p) if p == from => Some(a),
            AnyPin::In(p) if p == to => Some(b),
            _ => None,
        };
        let middle = a.lerp(b, 0.5);
        let below = |y| middle + egui::vec2(0.0, y);
        assert_eq!(tools.wire_near(below(8.0), 12.0, pin), Some((from, to)));
        assert_eq!(tools.wire_near(below(40.0), 12.0, pin), None);
        // A tool on top of it is what's meant.
        tools
            .snarl
            .insert_node(middle - egui::vec2(5.0, 5.0), Step::Invert);
        assert_eq!(tools.wire_near(below(8.0), 12.0, pin), None);
        // Wires begin and end at their dots, also those that go back.
        for (a, b) in [(a, b), (b, a)] {
            let points = curve(a, b);
            assert_eq!((points[0], points[64]), (a, b));
        }
    }

    #[test]
    fn analyses_change_the_look_of_all_nodes() {
        let looks = |tools: &Tools| -> Vec<Appearance> {
            let all = tools.filter().0.tools.into_iter();
            all.filter_map(|b| match b.step {
                Step::Appearance(look) => Some(look),
                _ => None,
            })
            .collect()
        };
        let mut tools = Tools::default();
        let (color, size) = (ColorBy::Column("kind".into()), SizeBy::Links);
        tools.dress(color.clone(), size.clone());
        let dressed = Appearance {
            color,
            size,
            ..Appearance::default()
        };
        assert_eq!(looks(&tools), std::slice::from_ref(&dressed));
        // A new one changes nothing yet, and analyses go on with the first.
        tools.add(Step::Appearance(Appearance::default()));
        tools.first_look().size = SizeBy::Custom(2.0);
        assert_eq!(looks(&tools)[0].size, SizeBy::Custom(2.0));
        assert_eq!(looks(&tools)[1], Appearance::default());
        // Chosen colors are kept too, whatever a group is called.
        let own = BTreeMap::from([("".into(), [1, 2, 3]), ("a \"b\".c".into(), [4, 5, 6])]);
        tools.first_look().chosen.insert("kind of [x]".into(), own);
        tools.first_look().gradient.add(0.25);
        let opened = Tools::restore(&view_of(&tools));
        assert_eq!(looks(&opened), looks(&tools));

        // One behind a filter is for the nodes that pass that, so analyses get another. It goes
        // before those, and the color stays.
        let mut tools = plain();
        let red = Appearance {
            color: ColorBy::Custom([255, 0, 0]),
            size: SizeBy::Same,
            ..Appearance::default()
        };
        tools.add(only(Field::Selected));
        tools.add(Step::Appearance(red.clone()));
        *tools.first_look() = dressed.clone();
        assert_eq!(looks(&tools), [red, dressed]);
        let chain = [(3, 1, 0), (4, 2, 0), (2, 3, 0), (0, 4, 0)];
        assert_eq!(wires(&tools), chain);
    }

    #[test]
    fn picks_keep_the_look_after_their_tool() {
        let community = |name: &str| Pick::Community("found community".into(), name.into());
        let mut tools = plain();
        tools.pick(&community("a"));
        let look = Step::Appearance(Appearance {
            size: SizeBy::Custom(3.0),
            ..Appearance::default()
        });
        tools.add(look.clone());
        assert!(tools.is_picked(&community("a")));
        tools.pick(&community("b"));
        assert!(tools.is_picked(&community("b")));
        assert!(has(&tools.snarl, &look));
        assert_eq!(wires(&tools).len(), 3);
    }

    fn conversion(column: &str, to: Option<Convert>) -> Conversion {
        Conversion {
            column: column.into(),
            to,
        }
    }

    #[test]
    fn tables_say_what_to_convert_once() {
        let mut tools = plain();
        let table = |all: &[(&str, Convert)]| {
            Step::Table(
                all.iter()
                    .map(|(name, how)| conversion(name, Some(*how)))
                    .collect(),
            )
        };
        tools.add_first(table(&[("a", Convert::Xy), ("b", Convert::Time)]));
        tools.add_first(table(&[("a", Convert::Xy), ("b", Convert::Text)]));
        let expected = [
            (Convert::Xy, "a".to_string()),
            (Convert::Time, "b".to_string()),
            (Convert::Text, "b".to_string()),
        ];
        assert_eq!(tools.conversions(), expected);
        let again = Tools::restore(&view_of(&tools));
        assert_eq!(again.conversions(), expected);
    }

    #[test]
    fn tidying_is_no_change_to_save_and_can_be_undone() {
        let mut tools = Tools {
            canvas: egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(400.0, 900.0)),
            ..Tools::default()
        };
        let moved = tools.filter().1[0];
        tools.put_in_order();
        assert_eq!(
            view_of(&tools).keys().collect::<Vec<_>>(),
            [HAS_APPEARANCE, HAS_HISTORY, HAS_LINKS]
        );
        let far = egui::pos2(500.0, 700.0);
        tools.snarl.get_node_info_mut(moved).unwrap().pos = far;
        tools.by_hand = true;
        assert!(!view_of(&tools).is_empty());
        // They stay there until they're tidied, which puts the others beside the first.
        tools.put_in_order();
        assert_eq!(tools.snarl.get_node_info(moved).unwrap().pos, far);
        tools.tidy_up();
        tools.put_in_order();
        let places: Vec<_> = tools.snarl.nodes_pos().map(|(at, _)| at).collect();
        assert!(places.contains(&far) && places.iter().all(|at| at.x >= far.x));
        tools.undo();
        assert_eq!(tools.snarl.get_node_info(moved).unwrap().pos, far);
        assert!(tools.by_hand);
    }

    /// What's saved of the tools.
    fn view_of(tools: &Tools) -> std::collections::BTreeMap<String, String> {
        let mut view = std::collections::BTreeMap::new();
        tools.save(&mut |name: &str, value| {
            view.insert(name.to_string(), value);
        });
        view
    }

    #[test]
    fn tools_survive_saving() {
        let mut tools = Tools::default();
        assert_eq!(
            view_of(&tools).keys().collect::<Vec<_>>(),
            [HAS_APPEARANCE, HAS_HISTORY, HAS_LINKS]
        );
        tools.add(Step::Where(Where {
            field: Field::Column("a \"b\"\n= c".into()),
            test: Test::AtMost,
            value: "2020".into(),
            not: true,
            more: vec![Where::default()],
            any: true,
        }));
        tools.add(Step::Appearance(Appearance::default()));
        tools.add(Step::Grow(Grow {
            along: Follow::NeededBy,
            steps: 3,
            keep: false,
        }));
        tools.add(Step::Show(Show::Color([1, 2, 3])));
        tools.by_hand = true;
        let again = Tools::restore(&view_of(&tools));
        assert_eq!(to_filter(&again.snarl).0, to_filter(&tools.snarl).0);

        let nonsense = [("node graph".to_string(), "boxes = 3".to_string())];
        let usual = Tools::restore(&nonsense.into());
        assert_eq!(to_filter(&usual.snarl).0, Filter::usual());
    }

    #[test]
    fn colors_stay_with_their_tool() {
        let mut tools = plain();
        tools.add(Step::Search(Search {
            text: "log(".into(),
            ..Search::default()
        }));
        tools.add(Step::Invert);
        let ids = tools.filter().1;
        tools.remember(&tools.filter().0, None);
        // Not right after adding it, since that would be one change.
        tools.changed -= Duration::from_secs(10);
        tools.colors.insert(ids[2], [1, 2, 3]);
        tools.remember(&tools.filter().0, None);
        tools.by_hand = true;

        let again = Tools::restore(&view_of(&tools));
        assert_eq!(again.filter().0, tools.filter().0);
        assert_eq!(again.filter().0.tools[2].color, Some([1, 2, 3]));
        // A tool that takes its place doesn't take its color.
        let mut other = again;
        other.take_out(other.filter().1[2]);
        other.add(Step::Invert);
        assert!(other.filter().0.tools.iter().all(|b| b.color.is_none()));
        // Giving a color can be undone by itself.
        tools.undo();
        assert_eq!(tools.filter().0.tools.len(), 4);
        assert!(tools.colors.is_empty());
    }

    #[test]
    fn older_projects_get_tools_for_settings() {
        let mut tools = plain();
        tools.pick(&Pick::Folder("src".into()));
        let mut view = view_of(&tools);
        // Taken out on purpose, they stay out.
        assert_eq!(wires(&Tools::restore(&view)).len(), 2);
        view.remove(HAS_SETTINGS);
        let tools = Tools::restore(&view);
        assert_eq!(wires(&tools).len(), 4);
        assert!(tools.is_picked(&Pick::Folder("src".into())));
    }

    #[test]
    fn results_keep_wires_from_every_kind_of_tool() {
        let mut tools = Tools::default();
        let ids = to_filter(&tools.snarl).1;
        let (end, look) = (ids[1], ids[3]);
        assert!(matches!(tools.snarl[look], Step::Appearance(_)));
        let out = |node| OutPinId { node, output: 0 };
        let input = |node| InPinId { node, input: 0 };
        let mut all = vec![out(look)];
        for step in [
            Step::Invert,
            Step::Table(vec![Conversion::default()]),
            Step::Combine(Combine::Both),
            Step::Analyze(Analysis::Communities),
            Step::Link(Linker::File),
            only(Field::Selected),
        ] {
            let node = tools.snarl.insert_node(egui::Pos2::ZERO, step);
            join(&mut tools.snarl, out(look), input(node));
            join(&mut tools.snarl, out(node), input(end));
            all.push(out(node));
        }
        all.push(out(ids[0]));
        join(&mut tools.snarl, out(ids[0]), input(end));
        let mut there = tools.snarl.in_pin(input(end)).remotes;
        there.sort();
        all.sort();
        assert_eq!(there, all);
    }

    #[test]
    fn the_layout_gets_room_for_its_axes() {
        let mut tools = Tools::default();
        let at = |tools: &Tools, step: Step| {
            let mut all = tools.snarl.nodes_ids_data();
            all.find(|(_, b)| b.value == step).unwrap().1.pos.x
        };
        let gap = |tools: &Tools| {
            let look = Step::Appearance(Appearance::first());
            at(tools, look) - at(tools, Step::Layout)
        };
        let start = at(&tools, Step::Data);
        tools.make_room(&Step::Layout);
        let wide = gap(&tools);
        assert!(wide >= step_width(&Step::Layout));
        // Once is enough, and what comes before stays where it is.
        tools.make_room(&Step::Layout);
        assert_eq!(gap(&tools), wide);
        assert_eq!(at(&tools, Step::Data), start);
    }

    #[test]
    fn projects_keep_the_names_of_tools() {
        // As saved when the tools were called Arrange, and Axes and Time.
        let filter: Filter = toml::from_str(
            "wires = []\n[[boxes]]\nat = [0.0, 0.0]\nstep = \"Arrange\"\n\
             [[boxes]]\nat = [0.0, 0.0]\nstep = \"Axes\"\n",
        )
        .unwrap();
        let steps: Vec<&Step> = filter.tools.iter().map(|b| &b.step).collect();
        assert_eq!(steps, [&Step::Layout, &Step::Timeline]);
    }

    #[test]
    fn one_tool_for_each_kind_of_setting() {
        let mut tools = Tools::default();
        assert!(can_add(&tools.snarl, &Step::Where(Where::default())));
        assert!(can_add(&tools.snarl, &Step::Timeline) && can_add(&tools.snarl, &Step::Invert));
        tools.add_timeline();
        tools.add_timeline();
        assert_eq!(to_filter(&tools.snarl).0.tools.len(), 5);
    }

    #[test]
    fn taking_out_a_tool_joins_those_beside_it() {
        let mut tools = plain();
        tools.add(Step::Invert);
        tools.add(Step::Where(Where::default()));
        let ids = to_filter(&tools.snarl).1;
        tools.take_out(ids[2]);
        // The filter moved up a place in the list.
        assert_eq!(wires(&tools), [(2, 1, 0), (0, 2, 0)]);
        tools.take_out(ids[3]);
        assert_eq!(wires(&tools), [(0, 1, 0)]);
        // Twice does nothing more.
        tools.take_out(ids[3]);
        assert_eq!(wires(&tools), [(0, 1, 0)]);
    }

    #[test]
    fn undo_takes_back_one_change() {
        let mut tools = plain();
        tools.add(Step::Invert);
        tools.remember(&to_filter(&tools.snarl).0, None);
        let node = to_filter(&tools.snarl).1[0];
        tools.take_out(node);
        tools.remember(&to_filter(&tools.snarl).0, None);
        assert_eq!(wires(&tools).len(), 1);
        tools.undo();
        assert_eq!(wires(&tools).len(), 2);
        tools.undo();
        assert_eq!(to_filter(&tools.snarl).0, Filter::new());
    }

    #[test]
    fn a_tool_that_is_off_stays_there() {
        let mut tools = plain();
        tools.add_analysis(Analysis::Communities);
        let step = Step::Analyze(Analysis::Communities);
        let mut nodes = tools.snarl.nodes_ids_data();
        let node = nodes.find(|(_, b)| b.value == step).unwrap().0;
        tools.remember(&tools.filter().0, None);
        tools.off.insert(node);
        assert!(tools.has_step(&step) && tools.is_off(&step) && !tools.uses(&step));

        // It's a change of its own, that's saved and can be undone.
        let again = Tools::restore(&view_of(&tools));
        assert!(again.is_off(&step));
        tools.remember(&tools.filter().0, None);
        tools.undo();
        assert!(tools.uses(&step));

        // Asking for it anew switches it on, and adds no other.
        let mut again = again;
        again.add_analysis(Analysis::Communities);
        assert!(again.uses(&step));
        assert_eq!(again.filter().0.tools.len(), tools.filter().0.tools.len());
    }

    #[test]
    fn a_pick_switches_its_tool_on() {
        let mut tools = plain();
        let pick = Pick::Folder("src".into());
        tools.pick(&pick);
        let node = tools.last_filters().0[0];
        tools.off.insert(node);
        assert!(!tools.is_picked(&pick));
        tools.pick(&pick);
        assert!(tools.is_picked(&pick));
        assert_eq!(tools.last_filters().0, [node]);
    }

    #[test]
    fn tables_that_are_off_convert_nothing() {
        let mut tools = plain();
        // One that isn't done yet converts nothing either.
        let columns = [("when", Some(Convert::Xy)), ("where", None), ("", None)];
        let columns = columns.map(|(name, to)| conversion(name, to));
        let node = tools.add(Step::Table(columns.into()));
        assert_eq!(tools.conversions().len(), 1);
        tools.off.insert(node);
        assert!(tools.conversions().is_empty());
    }

    #[test]
    fn a_narrow_tool_stays_narrow() {
        let mut tools = plain();
        let node = tools.add(Step::Table(vec![Conversion::default()]));
        tools.narrow.insert(node);
        let filter = tools.filter().0;
        let text = toml::to_string(&filter).unwrap();
        assert_eq!(text.matches("narrow").count(), 1, "{text}");
        let again = Tools::new(older::read(&text).unwrap());
        assert_eq!(again.filter().0, filter);
        assert_eq!(again.narrow.len(), 1);
    }

    #[test]
    fn another_graph_can_be_taken_back() {
        let mut tools = plain();
        tools.add(only(Field::Selected));
        let before = tools.filter().0;
        let other = Filter::usual();
        tools.replace(Tools::shared(other.clone(), &BTreeMap::new()), None);
        assert!(same_logic(&tools.filter().0, &other));
        tools.undo();
        assert!(same_logic(&tools.filter().0, &before));
    }

    #[test]
    fn picks_from_lists_become_tools() {
        let mut tools = plain();
        let folder = |path: &str| Pick::Folder(path.into());
        let community = |name: &str| Pick::Community("found community".into(), name.into());
        tools.pick(&folder("src"));
        assert!(tools.is_picked(&folder("src")) && !tools.is_picked(&folder("test")));
        // Another folder replaces it, and other kinds of things join it.
        tools.pick(&folder("test"));
        assert!(tools.is_picked(&folder("test")) && !tools.is_picked(&folder("src")));
        tools.pick(&community("a"));
        tools.pick(&Pick::Near(Toward::Needs));
        tools.pick(&Pick::Near(Toward::NeededBy));
        tools.pick(&Pick::Circle(vec!["a".into(), "b".into()]));
        assert_eq!(wires(&tools).len(), 5);
        assert!(tools.is_picked(&folder("test")) && tools.is_picked(&community("a")));
        assert!(tools.is_picked(&Pick::Near(Toward::NeededBy)));
        assert!(!tools.is_picked(&Pick::Near(Toward::Needs)));
        // The same again takes it out, wherever it is.
        tools.pick(&folder("test"));
        tools.unpick(&community(""));
        tools.pick(&Pick::Near(Toward::NeededBy));
        // Nodes that were selected are another kind of thing, so both can be there.
        let chosen = Pick::Chosen(vec!["c".into()]);
        tools.pick(&chosen);
        assert!(tools.is_picked(&chosen) && tools.picked_circle().is_some());
        tools.pick(&chosen);
        assert!(!tools.is_picked(&chosen), "again takes it out");
        tools.unpick(&Pick::Circle(Vec::new()));
        // Only the tool for folders is still there, ready for another.
        assert_eq!(wires(&tools), [(2, 1, 0), (0, 2, 0)]);
        tools.take_out(tools.filter().1[2]);
        assert_eq!(to_filter(&tools.snarl).0.tools.len(), 2);
        assert_eq!(wires(&tools), [(0, 1, 0)]);
        // And leaves no trace: the end is back where it was.
        let end = to_filter(&tools.snarl).0.tools[1].at[0];
        assert!(end <= APART, "{end}");
    }

    #[test]
    fn picks_leave_earlier_tools_alone() {
        let folder = |path: &str| Pick::Folder(path.into());
        let mut tools = plain();
        tools.pick(&folder("src"));
        tools.add(Step::Grow(Grow {
            along: Follow::NeededBy,
            steps: 0,
            keep: true,
        }));
        // What needs "src" isn't the same as showing "src".
        assert!(!tools.is_picked(&folder("src")));
        tools.pick(&folder("test"));
        let steps = to_filter(&tools.snarl).0.tools;
        assert!(steps.iter().any(|b| b.step == folder("src").step()));
        assert!(tools.is_picked(&folder("test")));
        // Without any end, there will be one.
        let mut empty = Tools::new(Filter::default());
        empty.pick(&folder("src"));
        assert_eq!(wires(&empty), [(1, 0, 0)]);
    }

    #[test]
    fn only_asking_for_it_zooms() {
        let mut tools = Tools::default();
        // What was just opened is shown as a whole.
        assert!(std::mem::take(&mut tools.fit) && tools.following);
        tools.stop_following();
        let new = tools.add(Step::Invert);
        tools.take_out(new);
        tools.start_search();
        tools.add_timeline();
        tools.tidy_up();
        tools.undo();
        assert!(tools.untidy && !tools.fit && !tools.following);
    }

    #[test]
    fn new_tools_move_into_view() {
        let canvas = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(500.0, 200.0));
        let moved = |x: f32, y: f32, w: f32| {
            let rect = egui::Rect::from_min_size(egui::pos2(x, y), egui::vec2(w, 50.0));
            into_view(rect, canvas)
        };
        assert_eq!(moved(50.0, 50.0, 100.0), egui::Vec2::ZERO);
        assert_eq!(moved(488.0, 50.0, 100.0), egui::vec2(-100.0, 0.0));
        assert_eq!(moved(-88.0, 188.0, 100.0), egui::vec2(100.0, -50.0));
        // Too wide: where it begins counts.
        assert_eq!(moved(112.0, 50.0, 900.0), egui::vec2(-100.0, 0.0));
    }

    #[test]
    fn many_tools_fit_a_low_panel() {
        let canvas = egui::Rect::from_min_size(egui::pos2(10.0, 700.0), egui::vec2(1000.0, 150.0));
        let mut snarl = Snarl::new();
        for i in 0..30 {
            let at = egui::pos2(APART * (i % 10) as f32, 150.0 * (i / 10) as f32);
            snarl.insert_node(at, Step::Invert);
        }
        let to_screen = fitting(canvas, &snarl, &HashMap::new());
        for (at, _) in snarl.nodes_pos() {
            let on_screen = to_screen * egui::Rect::from_min_size(at, TOOL);
            assert!(canvas.contains_rect(on_screen), "{on_screen}");
        }
        // Few of them aren't blown up.
        let mut one = Snarl::new();
        one.insert_node(egui::Pos2::ZERO, Step::Invert);
        assert_eq!(fitting(canvas, &one, &HashMap::new()).scaling, 1.0);
    }
}
